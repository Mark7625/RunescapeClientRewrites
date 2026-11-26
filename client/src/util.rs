pub fn load_until_failure<T>(count: i32, mut f: impl FnMut(i32) -> T) -> Vec<Option<T>> {
    let mut results = Vec::with_capacity(count as usize);
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    for i in 0..count {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(i)));
        match outcome {
            Ok(value) => results.push(Some(value)),
            Err(_) => break,
        }
    }
    std::panic::set_hook(prev_hook);
    while results.len() < count as usize {
        results.push(None);
    }
    results
}
