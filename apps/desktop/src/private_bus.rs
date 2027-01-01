//! Tests' own D-Bus: a dbus-daemon of their own with nothing on it but what
//! the test puts there (no service starts by itself), so what they check
//! are real D-Bus messages, and no desktop's services hear them.

use std::io::{BufRead as _, BufReader};
use std::os::unix::process::CommandExt as _;
use std::process::{Child, Command, Stdio};

pub struct Bus {
    daemon: Child,
    pub address: String,
    dir: std::path::PathBuf,
}

impl Bus {
    pub fn start() -> Bus {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sg-bus-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("bus.conf");
        // No <servicedir>: a name nobody owns is ServiceUnknown.
        let text = format!(
            r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <listen>unix:dir={}</listen>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>"#,
            dir.display()
        );
        std::fs::write(&conf, text).unwrap();
        let mut daemon = Command::new("dbus-daemon");
        daemon.arg(format!("--config-file={}", conf.display())).args(["--nofork", "--nopidfile", "--print-address=1"]).stdout(Stdio::piped());
        // Tests cut short (killed, or one aborted) drop nothing: the daemon
        // ran on, and with it the pipe their output goes to, which `./dev`
        // waits for the end of. So it goes when the thread that starts it
        // does: the test's own, which holds the bus.
        let us = std::process::id();
        // SAFETY: between fork and exec only prctl and getppid are called.
        unsafe {
            daemon.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                // Gone already, before it was asked for.
                if libc::getppid() as u32 != us {
                    return Err(std::io::ErrorKind::BrokenPipe.into());
                }
                Ok(())
            });
        }
        let mut daemon = daemon.spawn().expect("dbus-daemon (the dbus package) runs these tests' own bus");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap()).read_line(&mut address).unwrap();
        let address = address.trim().to_string();
        assert!(address.starts_with("unix:"), "dbus-daemon's address: {address:?}");
        Bus { daemon, address, dir }
    }

    /// A connection to build. A service is put on it here (`serve_at`, then
    /// `name`), not once it's up: `object_server().at` returns before zbus
    /// listens, and a call that comes in between is never answered.
    pub fn connection(&self) -> zbus::connection::Builder<'_> {
        zbus::connection::Builder::address(self.address.as_str()).unwrap()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    /// The other half of the test below, in a process of its own: a bus, and
    /// then it's killed. (Run by itself it does nothing.)
    #[test]
    fn killed_with_a_bus() {
        if std::env::var_os("SG_KILLED_WITH_A_BUS").is_some() {
            let bus = Bus::start();
            eprintln!("bus {} {}", bus.daemon.id(), bus.dir.display());
            // SAFETY: a signal to ourselves.
            unsafe { libc::raise(libc::SIGKILL) };
        }
    }

    /// Tests that are killed leave no dbus-daemon, and the pipe their output
    /// goes to ends.
    #[test]
    fn a_bus_goes_with_the_tests_that_were_killed() {
        let mut tests = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "private_bus::tests::killed_with_a_bus", "--nocapture"])
            .env("SG_KILLED_WITH_A_BUS", "1")
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = tests.stderr.take().unwrap();
        let (tx, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut all = String::new();
            let _ = said.read_to_string(&mut all);
            let _ = tx.send(all);
        });
        let status = tests.wait().unwrap();
        let said = ended.recv_timeout(crate::test_wait::WAIT).expect("the daemon still holds their pipe");
        assert!(!status.success(), "it was killed");
        let line = said.lines().find_map(|l| l.strip_prefix("bus ")).unwrap_or_else(|| panic!("no bus: {said}"));
        let (pid, dir) = line.split_once(' ').unwrap();
        // Gone, or dead and not yet collected by whoever has it now. A moment
        // later than its pipe: Linux closes a process's files before it
        // counts as dead.
        let start = std::time::Instant::now();
        loop {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            if !stat.contains("dbus-daemon") || stat.contains(") Z ") || stat.contains(") X ") {
                break;
            }
            assert!(start.elapsed() < crate::test_wait::WAIT, "it runs on: {stat}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
