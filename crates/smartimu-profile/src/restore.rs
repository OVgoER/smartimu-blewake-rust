//! Snapshot restore helpers.

use crate::{
    HostProfileSnapshot, HostProfileValidator, NodeProfileSnapshot, NodeProfileValidator,
    SnapshotStore,
};

/// Indicates whether a restored profile came from the persisted snapshot or the app default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoredProfileSource {
    /// A valid persisted snapshot was restored.
    Persisted,
    /// The persisted snapshot was missing or invalid, so the app default was used.
    Default,
}

/// Result of restoring a node profile snapshot.
#[derive(Debug, Clone)]
pub struct RestoredNodeProfile {
    /// The profile to use at runtime.
    pub profile: NodeProfileSnapshot,
    /// Whether the profile came from persisted storage or the app default.
    pub source: RestoredProfileSource,
}

/// Result of restoring a host profile snapshot.
#[derive(Debug, Clone)]
pub struct RestoredHostProfile {
    /// The profile to use at runtime.
    pub profile: HostProfileSnapshot,
    /// Whether the profile came from persisted storage or the app default.
    pub source: RestoredProfileSource,
}

/// Restore the node profile from persistent storage, falling back to the app default snapshot.
pub fn restore_node_profile<S>(
    store: &mut S,
    default_profile: &NodeProfileSnapshot,
) -> RestoredNodeProfile
where
    S: SnapshotStore<NodeProfileSnapshot>,
{
    let profile = match store.load() {
        Ok(Some(profile)) if NodeProfileValidator::validate(&profile).is_ok() => {
            return RestoredNodeProfile {
                profile,
                source: RestoredProfileSource::Persisted,
            };
        }
        _ => default_profile.clone(),
    };

    RestoredNodeProfile {
        profile,
        source: RestoredProfileSource::Default,
    }
}

/// Restore the host profile from persistent storage, falling back to the app default snapshot.
pub fn restore_host_profile<S>(
    store: &mut S,
    default_profile: &HostProfileSnapshot,
) -> RestoredHostProfile
where
    S: SnapshotStore<HostProfileSnapshot>,
{
    let profile = match store.load() {
        Ok(Some(profile)) if HostProfileValidator::validate(&profile).is_ok() => {
            return RestoredHostProfile {
                profile,
                source: RestoredProfileSource::Persisted,
            };
        }
        _ => default_profile.clone(),
    };

    RestoredHostProfile {
        profile,
        source: RestoredProfileSource::Default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DualSlotStore, FlashAccess, StoreError};

    const TEST_BASE_OFFSET: u32 = 0;
    const TEST_SECTOR_SIZE: u32 = 256;
    const SLOT_COUNT: usize = 2;

    struct TestFlash {
        storage: [u8; TEST_SECTOR_SIZE as usize * SLOT_COUNT],
    }

    impl Default for TestFlash {
        fn default() -> Self {
            Self {
                storage: [0xFF; TEST_SECTOR_SIZE as usize * SLOT_COUNT],
            }
        }
    }

    impl FlashAccess for TestFlash {
        fn read(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), StoreError> {
            let start = offset as usize;
            let end = start.saturating_add(buf.len());
            if end > self.storage.len() {
                return Err(StoreError::ReadFailed);
            }
            buf.copy_from_slice(&self.storage[start..end]);
            Ok(())
        }

        fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), StoreError> {
            let start = offset as usize;
            let end = start.saturating_add(data.len());
            if end > self.storage.len() {
                return Err(StoreError::WriteFailed);
            }
            self.storage[start..end].copy_from_slice(data);
            Ok(())
        }

        fn erase(&mut self, from: u32, to: u32) -> Result<(), StoreError> {
            let start = from as usize;
            let end = to as usize;
            if start > end || end > self.storage.len() {
                return Err(StoreError::EraseFailed);
            }
            for byte in &mut self.storage[start..end] {
                *byte = 0xFF;
            }
            Ok(())
        }
    }

    #[test]
    fn restore_node_uses_default_when_store_is_empty() {
        let mut store =
            DualSlotStore::new(TestFlash::default(), TEST_BASE_OFFSET, TEST_SECTOR_SIZE);
        let default_profile = NodeProfileSnapshot::default();

        let restored = restore_node_profile(&mut store, &default_profile);

        assert_eq!(restored.source, RestoredProfileSource::Default);
        assert_eq!(restored.profile.revision, default_profile.revision);
    }

    #[test]
    fn restore_node_prefers_valid_persisted_snapshot() {
        let mut store =
            DualSlotStore::new(TestFlash::default(), TEST_BASE_OFFSET, TEST_SECTOR_SIZE);
        let default_profile = NodeProfileSnapshot::default();

        let mut persisted = default_profile.clone();
        persisted.revision = 7;
        persisted.motion.motion_threshold_g = 2.4;
        store.save(&persisted).unwrap();

        let restored = restore_node_profile(&mut store, &default_profile);

        assert_eq!(restored.source, RestoredProfileSource::Persisted);
        assert_eq!(restored.profile.revision, 7);
        assert_eq!(restored.profile.motion.motion_threshold_g, 2.4);
    }

    #[test]
    fn restore_node_falls_back_after_corruption() {
        let mut store =
            DualSlotStore::new(TestFlash::default(), TEST_BASE_OFFSET, TEST_SECTOR_SIZE);
        let default_profile = NodeProfileSnapshot::default();

        let mut persisted = default_profile.clone();
        persisted.revision = 9;
        store.save(&persisted).unwrap();

        // Corrupt the payload bytes in the active slot.
        let payload_offset = TEST_SECTOR_SIZE + crate::RECORD_HEADER_SIZE as u32;
        store.flash_mut().storage[payload_offset as usize] ^= 0xAA;

        let restored = restore_node_profile(&mut store, &default_profile);

        assert_eq!(restored.source, RestoredProfileSource::Default);
        assert_eq!(restored.profile.revision, default_profile.revision);
    }

    #[test]
    fn restore_host_prefers_valid_persisted_snapshot() {
        let mut store =
            DualSlotStore::new(TestFlash::default(), TEST_BASE_OFFSET, TEST_SECTOR_SIZE);
        let default_profile = HostProfileSnapshot::default();

        let mut persisted = default_profile.clone();
        persisted.revision = 5;
        persisted.link.node_stale_timeout_ms = 1234;
        store.save(&persisted).unwrap();

        let restored = restore_host_profile(&mut store, &default_profile);

        assert_eq!(restored.source, RestoredProfileSource::Persisted);
        assert_eq!(restored.profile.revision, 5);
        assert_eq!(restored.profile.link.node_stale_timeout_ms, 1234);
    }
}
