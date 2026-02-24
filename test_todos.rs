// TODO: implement proper error handling
fn main() {
    // FIXME: this is broken on Linux
    println!("Hello, world!");

    // BUG: off-by-one error in loop
    for i in 0..10 {
        // HACK: temporary workaround for API limitation
        let result = i * 2;

        // XXX: remove this before release
        println!("{}", result);
    }

    // NOTE: this function is called from main.rs
    // WARN: deprecated API usage
    // PERF: consider caching this result
    // SAFETY: unchecked pointer dereference
    // REVIEW: needs second pair of eyes
}
