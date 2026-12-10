use std::io::BufRead;
use std::process::{Child, Command, Stdio};

use sabine_bridge::ActivityRegistry;

use super::*;
use crate::bridge::writer::BridgeWriter;

fn window() -> (Child, BridgeWriter) {
    let mut child = Command::new("cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("cat");
    let writer = BridgeWriter::spawn(child.stdin.take().expect("stdin"));
    (child, writer)
}

fn next_line(child: &mut Child) -> String {
    let mut line = String::new();
    std::io::BufReader::new(child.stdout.as_mut().expect("stdout"))
        .read_line(&mut line)
        .expect("line");
    line
}

#[test]
fn events_reach_only_the_window_they_are_sent_to() {
    let (mut first, first_writer) = window();
    let (mut second, second_writer) = window();
    let emitter = BridgeEventEmitter::default();
    emitter.attach(first.id(), first_writer, &ActivityRegistry::default());
    emitter.attach(second.id(), second_writer, &ActivityRegistry::default());
    assert!(emitter.emit_to(second.id(), "ping", serde_json::json!(2)));
    assert!(emitter.emit("ping", serde_json::json!(1)));
    assert_eq!(
        next_line(&mut first),
        "SABINE_WINDOW\t0\tSABINE_BRIDGE_EVENT\t\"ping\"\t1\n"
    );
    assert_eq!(
        next_line(&mut second),
        format!(
            "SABINE_WINDOW\t{}\tSABINE_BRIDGE_EVENT\t\"ping\"\t2\n",
            second.id()
        )
    );
    for mut child in [first, second] {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[test]
fn windows_opened_later_get_square_corners() {
    let (mut first, first_writer) = window();
    let emitter = BridgeEventEmitter::default();
    emitter.attach(first.id(), first_writer, &ActivityRegistry::default());
    assert!(emitter.set_square_corners(true));
    let (mut second, second_writer) = window();
    emitter.attach(second.id(), second_writer, &ActivityRegistry::default());
    let broadcast = format!("SABINE_WINDOW\t0\t{HOST_CONTROL_PREFIX}\tsquare-corners\t1\n");
    let attached = format!(
        "SABINE_WINDOW\t{}\t{HOST_CONTROL_PREFIX}\tsquare-corners\t1\n",
        second.id()
    );
    assert_eq!(next_line(&mut first), broadcast);
    assert_eq!(next_line(&mut second), attached);
    for mut child in [first, second] {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[test]
fn windows_opened_later_keep_running_for_the_apps_activities() {
    let activities = ActivityRegistry::default();
    let emitter = BridgeEventEmitter::default();
    let lease = activities.lease(
        sabine_bridge::ActivityOptions::new("sync"),
        Some(Arc::new(emitter.clone())),
    );
    let (mut child, writer) = window();
    emitter.attach(child.id(), writer, &activities);
    let record = lease.record().expect("running activity").clone();
    let begin = activity_control(&sabine_bridge::ActivityHostUpdate::Begin(record));
    assert_eq!(
        next_line(&mut child),
        format!("SABINE_WINDOW\t{}\t{begin}\n", child.id())
    );
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn calls_for_the_apps_window_reach_the_window_focused_last() {
    let (mut first, first_writer) = window();
    let (mut second, second_writer) = window();
    let emitter = BridgeEventEmitter::default();
    emitter.attach(first.id(), first_writer, &ActivityRegistry::default());
    emitter.attach(second.id(), second_writer, &ActivityRegistry::default());
    assert!(emitter.show());
    emitter.focused(second.id());
    assert!(emitter.hide());
    assert_eq!(
        next_line(&mut first),
        format!(
            "SABINE_WINDOW\t{}\t{HOST_CONTROL_PREFIX}\tshow\t1\n",
            first.id()
        )
    );
    assert_eq!(
        next_line(&mut second),
        format!(
            "SABINE_WINDOW\t{}\t{HOST_CONTROL_PREFIX}\thide\t1\n",
            second.id()
        )
    );
    for mut child in [first, second] {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[test]
fn detached_windows_receive_nothing() {
    let (mut child, writer) = window();
    let emitter = BridgeEventEmitter::default();
    emitter.attach(child.id(), writer, &ActivityRegistry::default());
    emitter.detach(child.id());
    assert!(!emitter.emit("ping", serde_json::json!({})));
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn broadcast_writes_once_to_a_shared_window_host() {
    let (mut host, writer) = window();
    let emitter = BridgeEventEmitter::default();
    emitter.attach(1, writer.clone(), &ActivityRegistry::default());
    emitter.attach(2, writer, &ActivityRegistry::default());
    assert!(emitter.emit("ping", serde_json::json!(1)));
    assert!(emitter.emit_to(2, "pong", serde_json::json!(2)));
    let mut reader = std::io::BufReader::new(host.stdout.take().expect("stdout"));
    let mut first = String::new();
    let mut second = String::new();
    reader.read_line(&mut first).expect("first line");
    reader.read_line(&mut second).expect("second line");
    assert_eq!(
        first,
        "SABINE_WINDOW\t0\tSABINE_BRIDGE_EVENT\t\"ping\"\t1\n"
    );
    assert_eq!(
        second,
        "SABINE_WINDOW\t2\tSABINE_BRIDGE_EVENT\t\"pong\"\t2\n"
    );
    let _ = host.kill();
    let _ = host.wait();
}
