//! Manual test peer: `cargo run --release -p ztorage-link --example peer -- <state-dir> <recv-dir> [send-file]`
//! Prints an invite, accepts every offer, and sends `send-file` to the first paired peer that is online.
use std::{path::PathBuf, time::Duration};
use ztorage_link::{Event, LinkNode};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dir, recv) = (PathBuf::from(&a[1]), PathBuf::from(&a[2]));
    let node = LinkNode::start(dir, "PC test peer".into(), recv).expect("start");
    let rx = node.subscribe();
    println!("PORT {}", node.port());
    println!("INVITE {}", node.invite().to_uri());
    let mut sent = false;
    loop {
        while let Ok(e) = rx.try_recv() {
            match e {
                Event::Offered { id, from, total, .. } => {
                    println!("OFFER from {from} ({total} bytes) -> accepting");
                    node.respond(id, true);
                }
                Event::Progress { done, total, speed_bps, .. } => println!("PROGRESS {done}/{total} {} MB/s", speed_bps / 1_048_576),
                other => println!("EVENT {other:?}"),
            }
        }
        if !sent
            && let Some(file) = a.get(3)
            && let Some((p, _)) = node.online().into_iter().next()
        {
            println!("SENDING to {}", p.name);
            node.send(&p.fingerprint, vec![PathBuf::from(file)]);
            sent = true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
