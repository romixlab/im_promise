use im_promise::{Promise, Statuses};

#[derive(Statuses)]
struct Panel {
    #[status(hide)]
    read: Promise<u32, std::io::Error>,
}

fn main() {}
