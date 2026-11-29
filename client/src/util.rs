// The panic hook is process-global, so concurrent catch_unwind-based work must be wrapped in a
// single call to this rather than each thread setting/restoring its own hook.
pub fn with_silent_panics<R>(f: impl FnOnce() -> R) -> R {
    // Only worth silencing where a panic is recoverable. Wasm has no unwinding, so one is the
    // end of the client either way, and swallowing the message with it helps nobody.
    if cfg!(target_arch = "wasm32") {
        return f();
    }
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = f();
    std::panic::set_hook(prev_hook);
    result
}

// Computes concurrently, then truncates at the first failure in index order. `f` reports a
// missing item by returning None: the original lets the read run off the end of the archive and
// reads the exception as the answer, which wasm has no way to catch.
pub fn parallel_load_until_failure<T: Send>(
    count: i32,
    f: impl Fn(i32) -> Option<T> + Sync,
) -> Vec<Option<T>> {
    let mut results: Vec<Option<T>> = parallel_for(count as usize, |i| f(i as i32));
    if let Some(first_failure) = results.iter().position(|r| r.is_none()) {
        for slot in results.iter_mut().skip(first_failure) {
            *slot = None;
        }
    }
    results
}

// Below this many items per thread, spawning a thread costs more than it saves.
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

    crate::platform::scope(|scope| {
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
