// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The process body of a servitor: one cartridge, stepped at 60 Hz on this machine.
//!
//! `bboxy450-servitor` speaks the servitor protocol on stdin and stdout and ends when that
//! link closes, so `ssh host bboxy450-servitor` is a deployment. `bboxy450-servitor --listen
//! ADDR` takes one connection at a time on a TCP socket and keeps the servitor running,
//! headless, between them; only `Stop` ends it.

use bboxy450_wasm::servitor::{Body, End, headless, serve};
use std::{net::TcpListener, sync::mpsc};

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut body = Body::new();
    match (args.next().as_deref(), args.next()) {
        (None, _) => {
            serve(&mut body, std::io::stdin(), std::io::stdout());
        }
        (Some("--listen"), Some(address)) => {
            let listener = TcpListener::bind(&address)?;
            eprintln!("bboxy450-servitor: listening on {}", listener.local_addr()?);
            let (found, connections) = mpsc::channel();
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    if found.send(stream).is_err() {
                        break;
                    }
                }
            });
            loop {
                let mut next = None;
                headless(&mut body, || {
                    next = connections.try_recv().ok();
                    next.is_some()
                });
                let stream = next.expect("headless returns with a connection");
                stream.set_nodelay(true)?;
                if serve(&mut body, stream.try_clone()?, stream) == End::Stopped {
                    break;
                }
            }
        }
        _ => {
            eprintln!("usage: bboxy450-servitor [--listen ADDR]");
            std::process::exit(2);
        }
    }
    Ok(())
}
