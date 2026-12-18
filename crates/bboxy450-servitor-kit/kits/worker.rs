// Started from a bboxy450-servitor-kit template: https://github.com/bboxy450/bboxy450-singularity/blob/main/crates/bboxy450-servitor-kit
// Template license: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
// Credit request: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
// The code you write here is yours.
//! A worker: no picture. It takes jobs from the `jobs` port and answers on `results`.
//! Here a job is any bytes and the answer is their sum; replace `work` with the real job.
//! Run it on any body: a pane, a process on another machine, a bootable image.
#![no_std]
use bboxy450_servitor::*;
use core::fmt::Write;

bboxy450_servitor::meta!(
    r#"{"title": "NAME", "ports": ["jobs", "results"], "job": "answers each message on jobs with a message on results", "watch": "read its log lines and its done count", "dismiss": "dismiss it by id; unanswered jobs stay queued"}"#
);

#[repr(C)]
#[derive(Clone, Copy)]
struct World {
    done: u32,
    refused: u32,
}
static mut WORLD: World = World { done: 0, refused: 0 };
bboxy450_servitor::state!(WORLD);

fn work(job: &[u8]) -> u32 {
    job.iter().map(|b| *b as u32).sum()
}

#[unsafe(no_mangle)]
pub extern "C" fn frame(_dt: f32) {
    let w = unsafe { &mut *core::ptr::addr_of_mut!(WORLD) };
    let mut job = [0u8; 4096];
    // A few jobs a tick: the host stops a call that runs too long.
    for _ in 0..8 {
        match recv("jobs", &mut job) {
            Ok(Some(n)) => {
                let mut answer = Line::<32>::new();
                let _ = write!(answer, "{}", work(&job[..n]));
                // The count moves only when the answer was taken.
                if send("results", answer.as_str().as_bytes()) {
                    w.done += 1;
                } else {
                    w.refused += 1;
                }
            }
            Ok(None) => break,
            Err(_) => {
                log("worker: a job is larger than 4096 bytes and stays queued");
                w.refused += 1;
                break;
            }
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
