//! A plugin that reports what its sandbox lets it do, for the confinement
//! tests: it answers `initialize` with whether it could read a file outside
//! its folders, write in its data folder and reach an address.

use std::io::{BufRead, Write};

fn main() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(request) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        if request.get("id").is_none() {
            continue;
        }
        let params = &request["params"];
        let outside = params["outside"].as_str().is_some_and(|path| std::fs::read(path).is_ok());
        let data = params["data_dir"].as_str().is_some_and(|folder| {
            std::fs::write(std::path::Path::new(folder).join("probe.txt"), b"written").is_ok()
        });
        let reached = params["address"].as_str().and_then(|address| address.parse().ok()).is_some_and(|address| {
            std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_secs(3)).is_ok()
        });
        let reply = serde_json::json!({"jsonrpc": "2.0", "id": request["id"], "result": {
            "protocol": params["protocol"], "outside": outside, "data": data, "reached": reached,
        }});
        if writeln!(stdout, "{reply}").and_then(|_| stdout.flush()).is_err() {
            break;
        }
    }
}
