//! Node application

use smartimu_core::{DeviceError, DeviceErrorCode, NodeState};
use smartimu_profile::NodeProfileSnapshot;
use smartimu_protocol::NodeConfigPatch;

use super::{NodeAction, NodeActionExecutor, NodeActions, NodeConfigManager, NodeStateMachine};

/// Node application
pub struct NodeApp {
    state_machine: NodeStateMachine,
    config_manager: NodeConfigManager,
    node_id: u32,
}

impl NodeApp {
    /// Create new node app
    pub fn new(node_id: u32) -> Self {
        Self {
            state_machine: NodeStateMachine::new(),
            config_manager: NodeConfigManager::new(),
            node_id,
        }
    }

    /// Create with an explicit default profile.
    pub fn with_profile(node_id: u32, profile: NodeProfileSnapshot) -> Self {
        Self {
            state_machine: NodeStateMachine::new(),
            config_manager: NodeConfigManager::with_profile(profile),
            node_id,
        }
    }

    /// Get node ID
    pub fn node_id(&self) -> u32 {
        self.node_id
    }

    /// Get state machine
    pub fn state_machine(&mut self) -> &mut NodeStateMachine {
        &mut self.state_machine
    }

    /// Get config manager
    pub fn config_manager(&mut self) -> &mut NodeConfigManager {
        &mut self.config_manager
    }

    /// Process motion wake event
    pub fn on_motion_wake(&mut self) -> NodeActions {
        self.state_machine
            .handle_event(smartimu_core::NodeEvent::MotionWakeDetected)
    }

    /// Process boot restored event
    pub fn on_boot_restored(&mut self) -> NodeActions {
        self.state_machine
            .handle_event(smartimu_core::NodeEvent::BootRestored)
    }

    /// Process telemetry tick
    pub fn on_telemetry_tick(&mut self) -> NodeActions {
        self.state_machine
            .handle_event(smartimu_core::NodeEvent::TelemetryTick)
    }

    /// Process link session opened
    pub fn on_link_session_opened(&mut self) -> NodeActions {
        self.state_machine
            .handle_event(smartimu_core::NodeEvent::LinkSessionOpened)
    }

    /// Process link session closed
    pub fn on_link_session_closed(&mut self) -> NodeActions {
        self.state_machine
            .handle_event(smartimu_core::NodeEvent::LinkSessionClosed)
    }

    /// Process config patch received
    pub fn on_config_patch_received(&mut self) -> NodeActions {
        self.state_machine
            .handle_event(smartimu_core::NodeEvent::NodeConfigPatchReceived)
    }

    /// Process config applied
    pub fn on_config_applied(&mut self) -> NodeActions {
        self.state_machine
            .handle_event(smartimu_core::NodeEvent::ConfigApplied)
    }

    /// Process idle timeout
    pub fn on_idle_timeout(&mut self) -> NodeActions {
        self.state_machine
            .handle_event(smartimu_core::NodeEvent::IdleTimeout)
    }

    /// Process battery critical
    pub fn on_battery_critical(&mut self) -> NodeActions {
        self.state_machine
            .handle_event(smartimu_core::NodeEvent::BatteryCritical)
    }

    /// Process fatal error
    pub fn on_fatal_error(&mut self) -> NodeActions {
        self.state_machine
            .handle_event(smartimu_core::NodeEvent::FatalError)
    }

    /// Apply a node configuration patch transactionally.
    ///
    /// The new profile becomes effective only after:
    /// 1) patch validation succeeds
    /// 2) persistence action succeeds
    /// 3) runtime apply action succeeds
    pub fn apply_config_patch<E: NodeActionExecutor>(
        &mut self,
        patch: &NodeConfigPatch,
        executor: &mut E,
    ) -> Result<(), DeviceError> {
        let previous_profile = self.config_manager.profile().clone();

        self.config_manager
            .apply_patch(patch)
            .map_err(Self::map_config_error)?;

        let actions = self.on_config_patch_received();
        if let Err(error) = self.execute_actions(&actions, executor) {
            // Keep source-of-truth snapshot consistent with effective runtime state.
            let _ = self.config_manager.apply_profile(previous_profile);
            // Exit ApplyingConfig state to avoid getting stuck.
            let cleanup = self.on_config_applied();
            let _ = self.execute_actions(&cleanup, executor);
            return Err(error);
        }

        let actions = self.on_config_applied();
        if let Err(error) = self.execute_actions(&actions, executor) {
            let _ = self.config_manager.apply_profile(previous_profile);
            return Err(error);
        }

        Ok(())
    }

    /// Execute generated actions via an external executor.
    pub fn execute_actions<E: NodeActionExecutor>(
        &mut self,
        actions: &NodeActions,
        executor: &mut E,
    ) -> Result<(), DeviceError> {
        for action in actions.iter().copied() {
            match action {
                NodeAction::RestoreImuFast => executor.restore_imu_fast()?,
                NodeAction::StartLinkAdvertising => executor.start_link_advertising()?,
                NodeAction::SendNodeHello => executor.send_node_hello(
                    self.node_id,
                    self.state(),
                    self.config_manager.revision(),
                )?,
                NodeAction::StartTelemetryLoop => executor.start_telemetry_loop()?,
                NodeAction::StopTelemetryLoop => executor.stop_telemetry_loop()?,
                NodeAction::PersistNodeProfile => {
                    executor.persist_node_profile(self.config_manager.profile())?
                }
                NodeAction::ApplyNodeConfig => {
                    executor.apply_node_profile(self.config_manager.profile())?
                }
                NodeAction::EnterDeepSleep => executor.enter_deep_sleep()?,
                NodeAction::RaiseFault => executor.raise_fault()?,
                NodeAction::None => {}
            }
        }

        Ok(())
    }

    /// Get current state
    pub fn state(&self) -> NodeState {
        self.state_machine.state().as_node_state()
    }

    /// Check if should enter deep sleep
    pub fn should_sleep(&self) -> bool {
        self.state_machine.can_sleep()
    }

    /// Check if should advertise
    pub fn should_advertise(&self) -> bool {
        self.state_machine.can_advertise()
    }

    /// Check if should report telemetry
    pub fn should_report(&self) -> bool {
        self.state_machine.can_report()
    }

    fn map_config_error(error: crate::config_manager::ConfigError) -> DeviceError {
        match error {
            crate::config_manager::ConfigError::ValidationFailed => {
                DeviceError::new(DeviceErrorCode::ConfigInvalid)
            }
            crate::config_manager::ConfigError::PersistenceFailed => {
                DeviceError::new(DeviceErrorCode::StorageInitFailed)
            }
            crate::config_manager::ConfigError::UnsupportedPatch => {
                DeviceError::new(DeviceErrorCode::NotSupported)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use smartimu_profile::{
        DualSlotStore, FlashAccess, RestoredProfileSource, SnapshotStore, StoreError,
        restore_node_profile,
    };
    use smartimu_protocol::NodeConfigPatch;

    use super::*;

    const TEST_BASE_OFFSET: u32 = 0;
    const TEST_SECTOR_SIZE: u32 = 256;

    #[derive(Clone)]
    struct SharedFlash {
        storage: Rc<RefCell<Vec<u8>>>,
    }

    impl SharedFlash {
        fn new(size: usize) -> Self {
            Self {
                storage: Rc::new(RefCell::new(vec![0xFF; size])),
            }
        }
    }

    impl FlashAccess for SharedFlash {
        fn read(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), StoreError> {
            let start = offset as usize;
            let end = start.saturating_add(buf.len());
            let storage = self.storage.borrow();
            if end > storage.len() {
                return Err(StoreError::ReadFailed);
            }
            buf.copy_from_slice(&storage[start..end]);
            Ok(())
        }

        fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), StoreError> {
            let start = offset as usize;
            let end = start.saturating_add(data.len());
            let mut storage = self.storage.borrow_mut();
            if end > storage.len() {
                return Err(StoreError::WriteFailed);
            }
            storage[start..end].copy_from_slice(data);
            Ok(())
        }

        fn erase(&mut self, from: u32, to: u32) -> Result<(), StoreError> {
            let start = from as usize;
            let end = to as usize;
            let mut storage = self.storage.borrow_mut();
            if start > end || end > storage.len() {
                return Err(StoreError::EraseFailed);
            }
            for byte in &mut storage[start..end] {
                *byte = 0xFF;
            }
            Ok(())
        }
    }

    struct TestNodeExecutor {
        store: DualSlotStore<SharedFlash>,
        applied_profile: Option<NodeProfileSnapshot>,
        restore_calls: usize,
        advertising_calls: usize,
        telemetry_calls: usize,
        sleep_calls: usize,
    }

    impl TestNodeExecutor {
        fn new(flash: SharedFlash) -> Self {
            Self {
                store: DualSlotStore::new(flash, TEST_BASE_OFFSET, TEST_SECTOR_SIZE),
                applied_profile: None,
                restore_calls: 0,
                advertising_calls: 0,
                telemetry_calls: 0,
                sleep_calls: 0,
            }
        }
    }

    impl NodeActionExecutor for TestNodeExecutor {
        fn restore_imu_fast(&mut self) -> Result<(), DeviceError> {
            self.restore_calls += 1;
            Ok(())
        }

        fn start_link_advertising(&mut self) -> Result<(), DeviceError> {
            self.advertising_calls += 1;
            Ok(())
        }

        fn send_node_hello(
            &mut self,
            _node_id: u32,
            _state: smartimu_core::NodeState,
            _profile_revision: u32,
        ) -> Result<(), DeviceError> {
            Ok(())
        }

        fn start_telemetry_loop(&mut self) -> Result<(), DeviceError> {
            self.telemetry_calls += 1;
            Ok(())
        }

        fn stop_telemetry_loop(&mut self) -> Result<(), DeviceError> {
            Ok(())
        }

        fn persist_node_profile(
            &mut self,
            profile: &NodeProfileSnapshot,
        ) -> Result<(), DeviceError> {
            self.store
                .save(profile)
                .map_err(|_| smartimu_core::DeviceErrorCode::StorageInitFailed.into())
        }

        fn apply_node_profile(&mut self, profile: &NodeProfileSnapshot) -> Result<(), DeviceError> {
            self.applied_profile = Some(profile.clone());
            Ok(())
        }

        fn enter_deep_sleep(&mut self) -> Result<(), DeviceError> {
            self.sleep_calls += 1;
            Ok(())
        }

        fn raise_fault(&mut self) -> Result<(), DeviceError> {
            Ok(())
        }
    }

    #[test]
    fn node_config_patch_is_applied_and_restored_after_restart() {
        let default_profile = NodeProfileSnapshot::default();
        let flash = SharedFlash::new((TEST_SECTOR_SIZE * 2) as usize);
        let mut app = NodeApp::with_profile(0x1234, default_profile.clone());
        let mut executor = TestNodeExecutor::new(flash.clone());

        let actions = app.on_motion_wake();
        app.execute_actions(&actions, &mut executor).unwrap();
        let actions = app.on_boot_restored();
        app.execute_actions(&actions, &mut executor).unwrap();
        let actions = app.on_link_session_opened();
        app.execute_actions(&actions, &mut executor).unwrap();

        let patch = NodeConfigPatch {
            sequence: 1,
            section: 0,
            field_index: 0,
            value_u32: 0,
            value_f32: 2.8,
        };

        app.apply_config_patch(&patch, &mut executor).unwrap();

        assert_eq!(
            executor
                .applied_profile
                .as_ref()
                .unwrap()
                .motion
                .motion_threshold_g,
            2.8
        );

        let mut reboot_store = DualSlotStore::new(flash, TEST_BASE_OFFSET, TEST_SECTOR_SIZE);
        let restored = restore_node_profile(&mut reboot_store, &default_profile);
        assert_eq!(restored.source, RestoredProfileSource::Persisted);
        assert_eq!(restored.profile.motion.motion_threshold_g, 2.8);
        assert_eq!(restored.profile.revision, 1);
    }

    #[test]
    fn node_returns_to_sleep_after_link_failure_and_idle_timeout() {
        let mut app = NodeApp::with_profile(0x1234, NodeProfileSnapshot::default());
        let mut executor = TestNodeExecutor::new(SharedFlash::new((TEST_SECTOR_SIZE * 2) as usize));

        let actions = app.on_motion_wake();
        app.execute_actions(&actions, &mut executor).unwrap();

        let actions = app.on_boot_restored();
        app.execute_actions(&actions, &mut executor).unwrap();

        let actions = app.on_link_session_opened();
        app.execute_actions(&actions, &mut executor).unwrap();

        let actions = app.on_link_session_closed();
        app.execute_actions(&actions, &mut executor).unwrap();

        let actions = app.on_idle_timeout();
        app.execute_actions(&actions, &mut executor).unwrap();

        assert_eq!(executor.advertising_calls, 1);
        assert_eq!(executor.telemetry_calls, 1);
        assert_eq!(executor.sleep_calls, 1);
        assert!(app.should_sleep());
    }

    #[test]
    fn deep_sleep_wake_restore_path_can_repeat() {
        let mut app = NodeApp::with_profile(0x1234, NodeProfileSnapshot::default());
        let mut executor = TestNodeExecutor::new(SharedFlash::new((TEST_SECTOR_SIZE * 2) as usize));

        let actions = app.on_motion_wake();
        app.execute_actions(&actions, &mut executor).unwrap();
        let actions = app.on_boot_restored();
        app.execute_actions(&actions, &mut executor).unwrap();

        let actions = app.on_battery_critical();
        app.execute_actions(&actions, &mut executor).unwrap();
        assert!(app.should_sleep());

        let actions = app.on_motion_wake();
        app.execute_actions(&actions, &mut executor).unwrap();
        let actions = app.on_boot_restored();
        app.execute_actions(&actions, &mut executor).unwrap();

        assert_eq!(executor.restore_calls, 2);
        assert_eq!(executor.advertising_calls, 2);
        assert!(app.should_advertise());
    }

    #[test]
    fn failed_patch_execution_rolls_back_profile() {
        struct FailingPersistExecutor;

        impl NodeActionExecutor for FailingPersistExecutor {
            fn restore_imu_fast(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn start_link_advertising(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn send_node_hello(
                &mut self,
                _node_id: u32,
                _state: smartimu_core::NodeState,
                _profile_revision: u32,
            ) -> Result<(), DeviceError> {
                Ok(())
            }

            fn start_telemetry_loop(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn stop_telemetry_loop(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn persist_node_profile(
                &mut self,
                _profile: &NodeProfileSnapshot,
            ) -> Result<(), DeviceError> {
                Err(DeviceError::new(DeviceErrorCode::StorageInitFailed))
            }

            fn apply_node_profile(
                &mut self,
                _profile: &NodeProfileSnapshot,
            ) -> Result<(), DeviceError> {
                Ok(())
            }

            fn enter_deep_sleep(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn raise_fault(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }
        }

        let mut app = NodeApp::with_profile(0x1234, NodeProfileSnapshot::default());
        let mut executor = FailingPersistExecutor;

        let _ = app.on_motion_wake();
        let _ = app.on_boot_restored();
        let _ = app.on_link_session_opened();

        let before = app.config_manager().profile().motion.motion_threshold_g;
        let patch = NodeConfigPatch {
            sequence: 1,
            section: 0,
            field_index: 0,
            value_u32: 0,
            value_f32: 3.3,
        };

        let result = app.apply_config_patch(&patch, &mut executor);
        assert!(result.is_err());
        assert_eq!(
            app.config_manager().profile().motion.motion_threshold_g,
            before
        );
    }
}
