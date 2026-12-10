use std::process::{Child, Command, Stdio};

use sabine_bridge::ActivityRegistry;

use super::*;
use crate::bridge::frame::Frame;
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

fn next_frame(child: &mut Child) -> (WindowId, String) {
    let (window, frame) = Frame::read_pipe(child.stdout.as_mut().expect("stdout"))
        .expect("frame")
        .expect("frame");
    (window, frame.line)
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
        next_frame(&mut first),
        (0, "SABINE_BRIDGE_EVENT\t\"ping\"\t1".to_string())
    );
    assert_eq!(
        next_frame(&mut second),
        (second.id(), "SABINE_BRIDGE_EVENT\t\"ping\"\t2".to_string())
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
    let control = format!("{HOST_CONTROL_PREFIX}\tsquare-corners\t1");
    assert_eq!(next_frame(&mut first), (0, control.clone()));
    assert_eq!(next_frame(&mut second), (second.id(), control));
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
    assert_eq!(next_frame(&mut child), (child.id(), begin));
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
        next_frame(&mut first),
        (first.id(), format!("{HOST_CONTROL_PREFIX}\tshow\t1"))
    );
    assert_eq!(
        next_frame(&mut second),
        (second.id(), format!("{HOST_CONTROL_PREFIX}\thide\t1"))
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
    let mut stdout = host.stdout.take().expect("stdout");
    let first = Frame::read_pipe(&mut stdout)
        .expect("first")
        .expect("first");
    let second = Frame::read_pipe(&mut stdout)
        .expect("second")
        .expect("second");
    assert_eq!(first, (0, Frame::line("SABINE_BRIDGE_EVENT\t\"ping\"\t1")));
    assert_eq!(second, (2, Frame::line("SABINE_BRIDGE_EVENT\t\"pong\"\t2")));
    let _ = host.kill();
    let _ = host.wait();
}
