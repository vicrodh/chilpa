//! logind's inhibitor lock is a file descriptor and ends when it closes. Inside Flatpak the system
//! bus is out of reach: the desktop's Inhibit portal answers instead, and its inhibition ends when
//! the connection that asked leaves the bus. Either way, dropping `Held` releases it.
use std::collections::HashMap;
use std::time::Duration;
use zbus::blocking::{connection::Builder, Connection};
use zbus::zvariant::{OwnedFd, Value};

const TIMEOUT: Duration = Duration::from_secs(5);
/// Of the portal's flags, suspend alone: the screen may still lock.
const SUSPEND: u32 = 4;

pub(crate) enum Held { Lock { _descriptor: OwnedFd }, Portal { _connection: Connection } }

pub(crate) fn hold(reason: &str) -> Result<Held, String> {
    let asked = if chilpa_dirs::sandbox() == chilpa_dirs::Sandbox::Flatpak { portal(reason) } else { logind(reason) };
    asked.map_err(|error| error.to_string())
}
fn logind(reason: &str) -> zbus::Result<Held> {
    let connection = Builder::system()?.method_timeout(TIMEOUT).build()?;
    let answer = connection.call_method(Some("org.freedesktop.login1"), "/org/freedesktop/login1", Some("org.freedesktop.login1.Manager"),
        "Inhibit", &("sleep:idle", "Chilpa", reason, "block"))?;
    Ok(Held::Lock { _descriptor: answer.body().deserialize()? })
}
fn portal(reason: &str) -> zbus::Result<Held> {
    let connection = Builder::session()?.method_timeout(TIMEOUT).build()?;
    let options = HashMap::from([("reason", Value::from(reason))]);
    connection.call_method(Some("org.freedesktop.portal.Desktop"), "/org/freedesktop/portal/desktop", Some("org.freedesktop.portal.Inhibit"),
        "Inhibit", &("", SUSPEND, options))?;
    Ok(Held::Portal { _connection: connection })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(reason: &str) -> bool {
        let connection = Builder::system().unwrap().method_timeout(TIMEOUT).build().unwrap();
        let answer = connection.call_method(Some("org.freedesktop.login1"), "/org/freedesktop/login1", Some("org.freedesktop.login1.Manager"), "ListInhibitors", &()).unwrap();
        let locks: Vec<(String, String, String, String, u32, u32)> = answer.body().deserialize().unwrap();
        locks.iter().any(|(what, _, why, mode, _, pid)| why == reason && what.contains("sleep") && mode == "block" && *pid == std::process::id())
    }

    #[test]
    #[ignore = "asks the running system's logind"]
    fn the_system_lists_the_lock_until_it_is_dropped() {
        let reason = "keep-awake test";
        let held = logind(reason).unwrap();
        assert!(listed(reason));
        drop(held);
        // logind notices the closed descriptor on its own time.
        assert!((0..20).any(|_| { std::thread::sleep(Duration::from_millis(100)); !listed(reason) }));
    }
}
