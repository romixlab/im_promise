use im_promise::{Promise, Statuses};

#[derive(Statuses)]
struct Panel {
    read: Promise<u32, String>,
}

fn main() {}
