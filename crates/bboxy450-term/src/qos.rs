// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Process entry classes. UI threads outrank logic; tools retain their own role.
pub fn startup(role: &str) {
    raise_descriptor_limit();
    match role {
        "supervisor" | "logic" | "mcp" => bbt_rt::qos::initiated_thread(),
        "desktop" | "ui" => bbt_rt::qos::interactive_thread(),
        _ => {}
    }
}

/// Finder and LaunchServices start the app with launchd's soft limit of 256
/// descriptors. The idle SQLite pool alone holds about 700 (64 connections,
/// each with its database, WAL, shm and a fence on every ancestor directory),
/// so startup died with CANTOPEN. Raise the soft limit once, in every process;
/// the hard limit is never touched. Returns the soft limit now in force.
pub fn raise_descriptor_limit() -> u64 {
    const WANTED: libc::rlim_t = 8192;
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: both calls only read or write the `rlimit` value passed in.
    unsafe {
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) != 0 {
            return 0;
        }
        let wanted = WANTED.min(limit.rlim_max);
        if limit.rlim_cur < wanted {
            let raised = libc::rlimit { rlim_cur: wanted, rlim_max: limit.rlim_max };
            if libc::setrlimit(libc::RLIMIT_NOFILE, &raised) == 0 {
                limit.rlim_cur = wanted;
            }
        }
    }
    limit.rlim_cur
}

#[cfg(test)]
mod tests {
    /// Broken control: without the raise, a 256 soft limit stays 256.
    #[test]
    fn a_launchd_sized_descriptor_limit_is_raised_and_the_hard_limit_kept() {
        let mut before = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        unsafe {
            assert_eq!(libc::getrlimit(libc::RLIMIT_NOFILE, &mut before), 0);
            let low = libc::rlimit { rlim_cur: 256, rlim_max: before.rlim_max };
            assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &low), 0);
        }
        let mut now = before;
        unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut now) };
        assert_eq!(now.rlim_cur, 256);
        let raised = super::raise_descriptor_limit();
        unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut now) };
        assert_eq!(now.rlim_cur, raised);
        assert_eq!(now.rlim_max, before.rlim_max);
        assert_eq!(raised, 8192.min(before.rlim_max));
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn measurement_flags_do_not_promote_tool_threads() {
        std::thread::spawn(|| {
            bbt_rt::qos::with_default_qos(|| {
                for role in ["", "--p1-headless", "--stall-test", "--headless", "plugin"] {
                    super::startup(role);
                    assert_eq!(bbt_rt::qos::requested_class(), 0x15, "{role}");
                }
            });
        })
        .join()
        .unwrap();
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn startup_role_ceilings() {
        for (role, expected) in [
            ("supervisor", 0x19),
            ("logic", 0x19),
            ("mcp", 0x19),
            ("desktop", 0x21),
            ("ui", 0x21),
        ] {
            std::thread::spawn(move || {
                super::startup(role);
                assert_eq!(bbt_rt::qos::requested_class(), expected, "{role}");
            })
            .join()
            .unwrap();
        }
    }
}
