//! How far a running sync is: its bytes, its speed and the time it has left.
use super::{Service, Status};
use chilpa_i18n as i18n;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Transfer { started: Option<Instant>, pace: chilpa_sync::pace::Pace }

impl Service {
    pub(super) fn start_transfer(&mut self) {
        self.transfer = Transfer::default();
        (self.status.done_bytes, self.status.total_bytes, self.status.speed, self.status.seconds_left) = (0, 0, 0, None);
    }
    pub(super) fn measure_transfer(&mut self, done: u64, total: u64) {
        let elapsed = self.transfer.started.get_or_insert_with(Instant::now).elapsed();
        self.transfer.pace.at(elapsed, done);
        (self.status.done_bytes, self.status.total_bytes) = (done, total);
        self.status.speed = self.transfer.pace.speed().unwrap_or(0);
        self.status.seconds_left = self.transfer.pace.left(done, total).map(|left| left.as_secs());
    }
}

/// `4 of 10 files · 1.2 GiB of 3.0 GiB · 20.0 MiB/s · About 2 min left`
pub(in crate::device_sync) fn transfer_text(status: &Status) -> String {
    let bytes = crate::device_sync::bytes;
    let moved = if status.total_bytes > 0 { i18n::t_args("{} of {}", &[&bytes(status.done_bytes.min(status.total_bytes)), &bytes(status.total_bytes)]) }
        else { status.transferred.clone() };
    let mut text = i18n::t_args("{} of {} files · {}", &[&status.completed.to_string(), &status.total.to_string(), &moved]);
    if status.phase != "transferring" || status.speed == 0 { return text; }
    text += &format!(" · {}/s", bytes(status.speed));
    if let Some(seconds) = status.seconds_left { text += &format!(" · {}", time_left(seconds)); }
    text
}

fn time_left(seconds: u64) -> String {
    let minutes = seconds.div_ceil(60);
    if seconds < 60 { i18n::t("Less than a minute left") }
    else if minutes < 60 { i18n::t_args("About {} min left", &[&minutes.to_string()]) }
    else { i18n::t_args("About {} h {} min left", &[&(minutes / 60).to_string(), &(minutes % 60).to_string()]) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MIB: u64 = 1 << 20;

    #[test]
    fn a_transfer_says_bytes_speed_and_time_only_while_it_runs() {
        let mut status = Status { phase: "transferring".into(), completed: 4, total: 10, done_bytes: 1536 * MIB, total_bytes: 3072 * MIB, ..Default::default() };
        assert_eq!(transfer_text(&status), "4 of 10 files · 1.5 GiB of 3.0 GiB");
        (status.speed, status.seconds_left) = (20 * MIB, Some(77));
        assert_eq!(transfer_text(&status), "4 of 10 files · 1.5 GiB of 3.0 GiB · 20.0 MiB/s · About 2 min left");
        status.phase = "cancelled".into();
        assert_eq!(transfer_text(&status), "4 of 10 files · 1.5 GiB of 3.0 GiB");
    }

    #[test]
    fn the_time_left_is_rounded_up_and_never_in_seconds() {
        assert_eq!(time_left(0), "Less than a minute left");
        assert_eq!(time_left(60), "About 1 min left");
        assert_eq!(time_left(61), "About 2 min left");
        assert_eq!(time_left(3541), "About 1 h 0 min left");
        assert_eq!(time_left(5400), "About 1 h 30 min left");
    }
}
