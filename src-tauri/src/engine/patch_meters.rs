//! Which patch meter slot each Output Patch uses — one numbering for the
//! whole machine.
//!
//! The audio callback adds every voice's level into a fixed set of slots
//! ([`PATCH_VU_SLOTS`]); the event loop then reports each slot's level with
//! the patch it belongs to. Slots used to be a patch's place in its own
//! workspace's patch table, so with two shows open, patch 1 of each landed in
//! the same meter. Here a patch keeps its slot by id, whichever workspace it
//! is in. When more patches have played than there are slots, the one used
//! least recently gives its slot up.

use std::sync::Mutex;

use uuid::Uuid;

use super::audio_engine::PATCH_VU_SLOTS;

struct Registry {
    /// Slot → (patch, last use: a counter).
    slots: [Option<(Uuid, u64)>; PATCH_VU_SLOTS],
    tick: u64,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    slots: [None; PATCH_VU_SLOTS],
    tick: 0,
});

/// The meter slot for `patch` (assigning one if needed).
pub fn slot_for(patch: Uuid) -> Option<u8> {
    let mut r = REGISTRY.lock().ok()?;
    r.tick += 1;
    let now = r.tick;
    if let Some(i) = r
        .slots
        .iter()
        .position(|s| matches!(s, Some((p, _)) if *p == patch))
    {
        r.slots[i] = Some((patch, now));
        return Some(i as u8);
    }
    let i = r.slots.iter().position(Option::is_none).or_else(|| {
        // All in use: the least recently used gives way.
        r.slots
            .iter()
            .enumerate()
            .min_by_key(|(_, s)| s.map(|(_, t)| t).unwrap_or(0))
            .map(|(i, _)| i)
    })?;
    r.slots[i] = Some((patch, now));
    Some(i as u8)
}

/// The patch currently using meter slot `slot`.
pub fn patch_in(slot: usize) -> Option<Uuid> {
    REGISTRY
        .lock()
        .ok()?
        .slots
        .get(slot)
        .copied()
        .flatten()
        .map(|(p, _)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_keeps_its_slot_and_two_patches_never_share_one() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let sa = slot_for(a).unwrap();
        let sb = slot_for(b).unwrap();
        assert_ne!(sa, sb, "patch 1 of two workspaces: two meters");
        assert_eq!(slot_for(a), Some(sa), "same patch, same meter");
        assert_eq!(patch_in(sa as usize), Some(a));
        assert_eq!(patch_in(sb as usize), Some(b));
    }

    #[test]
    fn the_least_recently_used_patch_gives_its_slot_up() {
        let keep = Uuid::new_v4();
        let ks = slot_for(keep).unwrap();
        // More patches than slots; `keep` stays in use throughout.
        for _ in 0..PATCH_VU_SLOTS * 2 {
            let p = Uuid::new_v4();
            let s = slot_for(p).unwrap();
            assert_ne!(s, ks, "a patch in use keeps its meter");
            assert_eq!(patch_in(s as usize), Some(p));
            assert_eq!(slot_for(keep), Some(ks));
        }
    }
}
