//! Host application

use smartimu_core::{DeviceError, DeviceErrorCode};
use smartimu_profile::HostProfileSnapshot;
use smartimu_protocol::HostConfigPatch;

use super::{
    HostAction, HostActionExecutor, HostActions, HostConfigManager, HostControlStateMachine,
    HostSessionPhase, HostSessionStateMachine, HostStatusSnapshot, NodeObservation,
};
use crate::control_sm::HostControlPhase;

/// Host application
pub struct HostApp {
    session_sm: HostSessionStateMachine,
    control_sm: HostControlStateMachine,
    config_manager: HostConfigManager,
    local_pose_ready: bool,
}

impl HostApp {
    /// Create new host app
    pub fn new() -> Self {
        Self {
            session_sm: HostSessionStateMachine::new(),
            control_sm: HostControlStateMachine::new(),
            config_manager: HostConfigManager::new(),
            local_pose_ready: false,
        }
    }

    /// Create with an explicit default profile.
    pub fn with_profile(profile: HostProfileSnapshot) -> Self {
        Self {
            session_sm: HostSessionStateMachine::new(),
            control_sm: HostControlStateMachine::new(),
            config_manager: HostConfigManager::with_profile(profile),
            local_pose_ready: false,
        }
    }

    /// Get session state machine
    pub fn session_sm(&mut self) -> &mut HostSessionStateMachine {
        &mut self.session_sm
    }

    /// Get control state machine
    pub fn control_sm(&mut self) -> &mut HostControlStateMachine {
        &mut self.control_sm
    }

    /// Get config manager
    pub fn config_manager(&mut self) -> &mut HostConfigManager {
        &mut self.config_manager
    }

    /// Apply a complete host profile, persist it, and push it into runtime components.
    pub fn apply_profile<E: HostActionExecutor>(
        &mut self,
        profile: HostProfileSnapshot,
        executor: &mut E,
    ) -> Result<(), DeviceError> {
        let previous_profile = self.config_manager.profile().clone();
        self.config_manager
            .apply_profile(profile)
            .map_err(Self::map_config_error)?;

        if let Err(error) = executor.persist_host_profile(self.config_manager.profile()) {
            let _ = self.config_manager.apply_profile(previous_profile);
            return Err(error);
        }

        if let Err(error) = executor.apply_host_profile(self.config_manager.profile()) {
            let _ = self.config_manager.apply_profile(previous_profile);
            return Err(error);
        }

        Ok(())
    }

    /// Apply a host configuration patch, persist it, and push it into runtime components.
    pub fn apply_config_patch<E: HostActionExecutor>(
        &mut self,
        patch: &HostConfigPatch,
        executor: &mut E,
    ) -> Result<(), DeviceError> {
        let previous_profile = self.config_manager.profile().clone();
        self.config_manager
            .apply_patch(patch)
            .map_err(Self::map_config_error)?;

        if let Err(error) = executor.persist_host_profile(self.config_manager.profile()) {
            let _ = self.config_manager.apply_profile(previous_profile);
            return Err(error);
        }

        if let Err(error) = executor.apply_host_profile(self.config_manager.profile()) {
            let _ = self.config_manager.apply_profile(previous_profile);
            return Err(error);
        }

        Ok(())
    }

    /// Initialize (called after boot)
    pub fn init(&mut self) -> HostActions {
        self.session_sm.on_boot_completed()
    }

    /// Handle node hello received
    pub fn on_node_hello(&mut self) -> HostActions {
        self.session_sm.on_node_hello()
    }

    /// Handle node telemetry received
    pub fn on_node_telemetry(&mut self) -> HostActions {
        let mut actions = self.session_sm.on_node_telemetry();
        if self.control_sm.is_enabled() && self.local_pose_ready {
            let control = self.control_sm.on_fresh_pose();
            actions.extend_from(&control);
        }
        actions
    }

    /// Handle node timeout
    pub fn on_node_timeout(&mut self) -> HostActions {
        let mut actions = self.session_sm.on_node_timeout();
        let control = self.control_sm.on_node_lost();
        actions.extend_from(&control);
        actions
    }

    /// Handle node disconnected
    pub fn on_node_disconnected(&mut self) -> HostActions {
        let mut actions = self.session_sm.on_node_disconnected();
        let control = self.control_sm.on_node_lost();
        actions.extend_from(&control);
        actions
    }

    /// Handle local pose becoming ready or receiving a fresh update.
    pub fn on_local_pose_ready(&mut self) -> HostActions {
        self.local_pose_ready = true;
        if self.control_sm.is_enabled() && self.session_sm.is_node_online() {
            return self.control_sm.on_fresh_pose();
        }
        HostActions::new()
    }

    /// Enable control
    pub fn enable_control(&mut self) -> HostActions {
        self.control_sm.enable();
        if self.local_pose_ready && self.session_sm.is_node_online() {
            return self.control_sm.on_fresh_pose();
        }
        HostActions::new()
    }

    /// Disable control
    pub fn disable_control(&mut self) -> HostActions {
        self.control_sm.disable()
    }

    /// Handle invalid pose input.
    pub fn on_pose_invalid(&mut self) -> HostActions {
        self.control_sm.on_pose_invalid()
    }

    /// Handle emergency stop.
    pub fn on_emergency_stop(&mut self) -> HostActions {
        self.control_sm.on_emergency_stop()
    }

    /// Handle recovery request.
    pub fn on_recovery_requested(&mut self) -> HostActions {
        self.control_sm.on_recovery()
    }

    /// Handle host-side fatal error.
    pub fn on_fatal_error(&mut self) -> HostActions {
        let mut actions = self.session_sm.on_fatal_error();
        let control = self.control_sm.on_emergency_stop();
        actions.extend_from(&control);
        actions
    }

    /// Check if node is online
    pub fn is_node_online(&self) -> bool {
        self.session_sm.is_node_online()
    }

    /// Check if should track
    pub fn should_track(&self) -> bool {
        self.control_sm.state() == HostControlPhase::Tracking
    }

    /// Check whether local pose is ready.
    pub fn is_local_pose_ready(&self) -> bool {
        self.local_pose_ready
    }

    /// Get the current session phase.
    pub fn session_phase(&self) -> HostSessionPhase {
        self.session_sm.state()
    }

    /// Get the current control phase.
    pub fn control_phase(&self) -> HostControlPhase {
        self.control_sm.state()
    }

    /// Build a queryable host status snapshot.
    pub fn status_snapshot(&self, node_observation: &NodeObservation) -> HostStatusSnapshot {
        HostStatusSnapshot::from_parts(
            self.session_phase(),
            self.control_phase(),
            self.local_pose_ready,
            self.is_node_online(),
            node_observation,
        )
    }

    /// Execute generated host actions via an external executor.
    pub fn execute_actions<E: HostActionExecutor>(
        &mut self,
        actions: &HostActions,
        executor: &mut E,
    ) -> Result<(), DeviceError> {
        for action in actions.iter().copied() {
            match action {
                HostAction::StartLocalPose => executor.start_local_pose()?,
                HostAction::StartNodeDiscovery => executor.start_node_discovery()?,
                HostAction::MarkNodeOnline => executor.mark_node_online()?,
                HostAction::MarkNodeStale => executor.mark_node_stale()?,
                HostAction::ComputeRelativePose => executor.compute_relative_pose()?,
                HostAction::PublishServoTarget => executor.publish_servo_target()?,
                HostAction::HoldServoTarget => executor.hold_servo_target()?,
                HostAction::CenterServo => executor.center_servo()?,
                HostAction::DisableServoOutput => executor.disable_servo_output()?,
                HostAction::RaiseFault => executor.raise_fault()?,
                HostAction::None => {}
            }
        }

        Ok(())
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

impl Default for HostApp {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use smartimu_profile::{
        DualSlotStore, FlashAccess, RestoredProfileSource, SnapshotStore, StoreError,
        restore_host_profile,
    };
    use smartimu_protocol::HostConfigPatch;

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

    struct TestHostExecutor {
        store: DualSlotStore<SharedFlash>,
        applied_profile: Option<HostProfileSnapshot>,
        compute_calls: usize,
        publish_calls: usize,
    }

    impl TestHostExecutor {
        fn new(flash: SharedFlash) -> Self {
            Self {
                store: DualSlotStore::new(flash, TEST_BASE_OFFSET, TEST_SECTOR_SIZE),
                applied_profile: None,
                compute_calls: 0,
                publish_calls: 0,
            }
        }
    }

    impl HostActionExecutor for TestHostExecutor {
        fn start_local_pose(&mut self) -> Result<(), DeviceError> {
            Ok(())
        }

        fn start_node_discovery(&mut self) -> Result<(), DeviceError> {
            Ok(())
        }

        fn mark_node_online(&mut self) -> Result<(), DeviceError> {
            Ok(())
        }

        fn mark_node_stale(&mut self) -> Result<(), DeviceError> {
            Ok(())
        }

        fn compute_relative_pose(&mut self) -> Result<(), DeviceError> {
            self.compute_calls += 1;
            Ok(())
        }

        fn publish_servo_target(&mut self) -> Result<(), DeviceError> {
            self.publish_calls += 1;
            Ok(())
        }

        fn hold_servo_target(&mut self) -> Result<(), DeviceError> {
            Ok(())
        }

        fn center_servo(&mut self) -> Result<(), DeviceError> {
            Ok(())
        }

        fn disable_servo_output(&mut self) -> Result<(), DeviceError> {
            Ok(())
        }

        fn persist_host_profile(
            &mut self,
            profile: &HostProfileSnapshot,
        ) -> Result<(), DeviceError> {
            self.store
                .save(profile)
                .map_err(|_| DeviceError::new(DeviceErrorCode::StorageInitFailed))
        }

        fn apply_host_profile(&mut self, profile: &HostProfileSnapshot) -> Result<(), DeviceError> {
            self.applied_profile = Some(profile.clone());
            Ok(())
        }

        fn raise_fault(&mut self) -> Result<(), DeviceError> {
            Ok(())
        }
    }

    #[test]
    fn host_config_patch_is_applied_and_restored_after_restart() {
        let default_profile = HostProfileSnapshot::default();
        let flash = SharedFlash::new((TEST_SECTOR_SIZE * 2) as usize);
        let mut app = HostApp::with_profile(default_profile.clone());
        let mut executor = TestHostExecutor::new(flash.clone());

        let patch = HostConfigPatch {
            sequence: 1,
            section: 2,
            field_index: 4,
            value_u32: 1600,
            value_f32: 0.0,
        };

        app.apply_config_patch(&patch, &mut executor).unwrap();

        assert_eq!(
            executor
                .applied_profile
                .as_ref()
                .unwrap()
                .link
                .node_stale_timeout_ms,
            1600
        );

        let mut reboot_store = DualSlotStore::new(flash, TEST_BASE_OFFSET, TEST_SECTOR_SIZE);
        let restored = restore_host_profile(&mut reboot_store, &default_profile);
        assert_eq!(restored.source, RestoredProfileSource::Persisted);
        assert_eq!(restored.profile.link.node_stale_timeout_ms, 1600);
        assert_eq!(restored.profile.revision, 1);
    }

    #[test]
    fn host_publishes_servo_actions_when_pose_and_node_are_ready() {
        let profile = HostProfileSnapshot::default();
        let flash = SharedFlash::new((TEST_SECTOR_SIZE * 2) as usize);
        let mut app = HostApp::with_profile(profile);
        let mut executor = TestHostExecutor::new(flash);

        let actions = app.init();
        app.execute_actions(&actions, &mut executor).unwrap();

        let actions = app.enable_control();
        app.execute_actions(&actions, &mut executor).unwrap();

        let actions = app.on_local_pose_ready();
        app.execute_actions(&actions, &mut executor).unwrap();

        let actions = app.on_node_hello();
        app.execute_actions(&actions, &mut executor).unwrap();

        let actions = app.on_node_telemetry();
        app.execute_actions(&actions, &mut executor).unwrap();

        assert!(executor.compute_calls > 0);
        assert!(executor.publish_calls > 0);
    }

    #[test]
    fn failed_host_patch_rolls_back_profile() {
        struct FailingPersistExecutor;

        impl HostActionExecutor for FailingPersistExecutor {
            fn start_local_pose(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn start_node_discovery(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn mark_node_online(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn mark_node_stale(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn compute_relative_pose(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn publish_servo_target(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn hold_servo_target(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn center_servo(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn disable_servo_output(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }

            fn persist_host_profile(
                &mut self,
                _profile: &HostProfileSnapshot,
            ) -> Result<(), DeviceError> {
                Err(DeviceError::new(DeviceErrorCode::StorageInitFailed))
            }

            fn apply_host_profile(
                &mut self,
                _profile: &HostProfileSnapshot,
            ) -> Result<(), DeviceError> {
                Ok(())
            }

            fn raise_fault(&mut self) -> Result<(), DeviceError> {
                Ok(())
            }
        }

        let mut app = HostApp::with_profile(HostProfileSnapshot::default());
        let mut executor = FailingPersistExecutor;
        let before = app.config_manager().profile().link.node_stale_timeout_ms;
        let patch = HostConfigPatch {
            sequence: 1,
            section: 2,
            field_index: 4,
            value_u32: before + 100,
            value_f32: 0.0,
        };

        let result = app.apply_config_patch(&patch, &mut executor);
        assert!(result.is_err());
        assert_eq!(
            app.config_manager().profile().link.node_stale_timeout_ms,
            before
        );
    }
}
