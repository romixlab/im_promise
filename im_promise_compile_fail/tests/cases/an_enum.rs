use im_promise::{Promise, Statuses};

#[derive(Statuses)]
enum Panel {
    Loading(Promise<u32, std::io::Error>),
}

fn main() {}
