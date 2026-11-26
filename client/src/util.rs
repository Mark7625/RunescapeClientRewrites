// The panic hook is process-global, so setting/restoring it concurrently from multiple threads
// would race and could permanently clobber it (e.g. leaving later, real panics silently
// swallowed). Callers doing concurrent catch_unwind-based work must wrap all of it in a single
// call to this.
pub fn with_silent_panics<R>(f: impl FnOnce() -> R) -> R {
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = f();
    std::panic::set_hook(prev_hook);
    result
}

// Parallel version of load_until_failure: computes every index concurrently (caller must
// already be inside with_silent_panics), then truncates at the first failure in index order so
// the kept entries match what the sequential, stop-at-first-failure version would have kept.
pub fn parallel_load_until_failure<T: Send>(
    count: i32,
    f: impl Fn(i32) -> T + Sync,
) -> Vec<Option<T>> {
    let mut results: Vec<Option<T>> = parallel_for(count as usize, |i| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(i as i32))).ok()
    });
    if let Some(first_failure) = results.iter().position(|r| r.is_none()) {
        for slot in results.iter_mut().skip(first_failure) {
            *slot = None;
        }
    }
    results
}

// Below this many items per thread, the cost of spawning a thread (especially when this is
// called from a thread that's itself one of several already running in parallel, e.g. boot's
// per-archive loading threads) outweighs what parallelizing the work saves.
const MIN_ITEMS_PER_THREAD: usize = 4;

pub fn parallel_for<R: Send>(count: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
    if count == 0 {
        return Vec::new();
    }
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(count)
        .min((count / MIN_ITEMS_PER_THREAD).max(1));
    let chunk_size = count.div_ceil(workers);

    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..count)
            .step_by(chunk_size)
            .map(|start| {
                let end = (start + chunk_size).min(count);
                let f = &f;
                scope.spawn(move || (start..end).map(|i| f(i)).collect::<Vec<R>>())
            })
            .collect();

        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    })
}
