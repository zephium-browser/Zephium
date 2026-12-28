//! Process totals include the other windows, even when the check is driving
//! just one. Only counts leave the process.
pub(in crate::shell) fn sample(label: &str, windows: usize) {
    // SAFETY: SQLite's process counter needs no connection or query.
    let sqlite = unsafe { rusqlite::ffi::sqlite3_memory_used() };
    #[cfg(target_os = "macos")]
    if let Some([heap, reserved, graphics, media]) = allocations() {
        println!("MEASURE memory {label} {windows} {sqlite} {heap} {reserved} {graphics} {media}");
        return;
    }
    println!("MEASURE memory {label} {windows} {sqlite}");
}

#[cfg(target_os = "macos")]
fn allocations() -> Option<[u64; 4]> {
    use mach2::{
        task::task_info,
        task_info::{task_vm_info, TASK_VM_INFO},
        traps::mach_task_self,
    };

    #[derive(Default)]
    #[repr(C)]
    struct MallocStatistics {
        blocks_in_use: u32,
        size_in_use: usize,
        max_size_in_use: usize,
        size_allocated: usize,
    }

    unsafe extern "C" {
        fn malloc_zone_statistics(zone: *const std::ffi::c_void, stats: *mut MallocStatistics);
    }

    let mut heap = MallocStatistics::default();
    let mut vm = task_vm_info::default();
    let mut count = (size_of::<task_vm_info>() / size_of::<i32>()) as u32;
    // SAFETY: null sums all malloc zones into malloc_statistics_t. The
    // process task port is stable. Mach reads the capacity in integer words.
    let result = unsafe {
        malloc_zone_statistics(std::ptr::null(), &mut heap);
        task_info(
            mach_task_self(),
            TASK_VM_INFO,
            (&raw mut vm).cast(),
            &mut count,
        )
    };
    if result != 0
        || count as usize * size_of::<i32>()
            < std::mem::offset_of!(task_vm_info, ledger_tag_graphics_nofootprint)
    {
        return None;
    }
    Some([
        heap.size_in_use as u64,
        heap.size_allocated as u64,
        (vm.ledger_tag_graphics_footprint + vm.ledger_tag_graphics_footprint_compressed)
            .try_into()
            .ok()?,
        (vm.ledger_tag_media_footprint + vm.ledger_tag_media_footprint_compressed)
            .try_into()
            .ok()?,
    ])
}
