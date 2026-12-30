// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use reconsole_protocol::write_frame;
use reconsole_tty::{Boundary, Output};

fn trace_at(events: &[(u64, usize)]) -> Trace {
    let mut t = Trace::default();
    for &(time, size) in events {
        t.bytes.resize(t.bytes.len() + size, b'x');
        t.record(time);
    }
    t
}

#[test]
fn a_stall_is_charged_once_even_when_the_next_read_is_already_queued() {
    let t = trace_at(&[(0, 1000), (400_000, 100), (2_000_000, 10)]);
    // 8 kbit/s = 1 byte/ms. First read crosses the pause at 500 ms;
    // the second waits for it. A later idle link starts immediately.
    let m = link(&t.batches(0), &[1000, 100, 10], 8, 120, 250);
    assert_eq!(m["read_age_us"]["p95"], 1_310_000);
    assert_eq!(m["read_age_us"]["p50"], 1_010_000);
    assert_eq!(m["last_read_us"], 70_000);
    assert_eq!(m["peak_unacked_bytes"], 1100);
}

#[test]
fn deadlines_do_not_slide_or_drop_the_final_partial_batch() {
    let t = trace_at(&[(0, 3), (7000, 2), (8000, 1), (9000, 32768), (12000, 3)]);
    let batches = t.batches(8000);
    let flushes: Vec<_> = batches.iter().map(|b| (b.ready_us, b.data.len())).collect();
    assert_eq!(flushes, [(8000, 5), (9000, 1), (9000, 32768), (12000, 3)]);
    assert_eq!(t.batches(0).len(), 5);
    let m = link(&batches, &[5, 1, 32768, 3], 8000, 0, 0);
    assert_eq!(m["read_age_us"]["n"], 5);
    assert_eq!(m["last_read_us"], 29772);
}

#[test]
fn merged_logs_are_available_before_the_next_flush() {
    let t = trace_at(&[(0, 16384), (1000, 16384), (2000, 1)]);
    let batches = t.batches(8_000);
    for codec in [
        Codec::Brotli(1),
        Codec::Brotli(4),
        Codec::Zstd(1),
        Codec::Gzip(1),
    ] {
        let sample = codec.run(&batches).unwrap();
        assert_eq!(sample.sizes.len(), 2);
        assert!(sample.sizes[0] < batches[0].data.len());
    }
}

#[test]
fn every_codec_releases_each_prefix_even_inside_utf8_and_commit_records() {
    let mut data = Vec::new();
    Output::Bytes("中\x1b[32mA".as_bytes())
        .append_frame(&mut data)
        .unwrap();
    Output::Commit(Boundary {
        sequence: 1,
        next: 12,
        ..Default::default()
    })
    .append_frame(&mut data)
    .unwrap();
    let mut input = Vec::new();
    write_frame(
        &mut input,
        br#"{"ok":{"scrollback":{"version":1,"session_id":"0123456789abcdef0123456789abcdef"}}}"#,
    )
    .unwrap();
    input.extend_from_slice(&data);
    let mut t = Trace::from_bridge(&input[..]).unwrap();
    t.bytes.clear();
    t.reads.clear();
    for (i, b) in data.into_iter().enumerate() {
        t.bytes.push(b);
        t.record(i as u64);
    }
    assert_eq!(
        t.inspect().unwrap(),
        json!({"vt_bytes":9,"commits":1,"activity":0,"same_history_with_vt":0})
    );
    for codec in [Codec::Zstd(1), Codec::Gzip(1), Codec::Brotli(4)] {
        let sample = codec.run(&t.batches(0)).unwrap();
        assert_eq!(sample.sizes.len(), t.bytes.len());
        assert!(sample.sizes.iter().all(|&size| size > 0));
    }
    input.pop();
    let truncated = Trace::from_bridge(&input[..]).unwrap();
    assert_eq!(
        truncated.inspect().unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );
}

#[test]
fn a_steady_history_can_publish_a_new_screen_but_an_empty_commit_has_no_vt() {
    let mut input = Vec::new();
    write_frame(
        &mut input,
        br#"{"ok":{"scrollback":{"version":1,"session_id":"0123456789abcdef0123456789abcdef"}}}"#,
    )
    .unwrap();
    for (seq, text) in [(0, "Plan"), (0, "\rDone"), (0, ""), (1, "\r\n")] {
        if !text.is_empty() {
            Output::Bytes(text.as_bytes())
                .append_frame(&mut input)
                .unwrap();
        }
        Output::Commit(Boundary {
            sequence: seq,
            ..Default::default()
        })
        .append_frame(&mut input)
        .unwrap();
    }
    let records = Trace::from_bridge(&input[..]).unwrap().inspect().unwrap();
    assert_eq!(records["commits"], 4);
    assert_eq!(records["same_history_with_vt"], 1);
}

#[tokio::test]
async fn ssh_counts_packet_overhead_and_a_separate_zstd_finish_even_after_expansion() {
    let mut t = trace_at(&[(0, trace::READ_SIZE), (1, trace::READ_SIZE), (2, 1)]);
    // The second full batch expands past the SSH packet boundary under Zstd.
    let mut seed = 0x5243_5632_u32;
    for byte in &mut t.bytes[trace::READ_SIZE..2 * trace::READ_SIZE] {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        *byte = seed as u8;
    }
    let samples = ssh::measure(&t.batches(0)).await.unwrap();
    let [plain, zlib, zstd] = samples.as_slice() else {
        panic!("missing SSH comparison")
    };
    assert_eq!(plain.application_bytes, t.bytes.len());
    assert_eq!(zlib.application_bytes, t.bytes.len());
    assert!(plain.sizes[0] > trace::READ_SIZE && plain.sizes[2] > 1);
    for sample in [zlib, zstd] {
        assert!(sample.sizes[0] < plain.sizes[0]);
        assert!(sample.sizes[1] > trace::READ_SIZE);
        assert!(sample.sizes[2] > 1);
    }
    assert_eq!((plain.trailer, zlib.trailer), (0, 0));
    assert!(zstd.trailer > 0);
}

#[test]
fn legacy_bytes_are_not_sniffed_and_an_unknown_ack_is_not_a_downgrade() {
    let mut input = Vec::new();
    write_frame(&mut input, br#"{"ok":true}"#).unwrap();
    input.extend_from_slice(&[0; 36]);
    let trace = Trace::from_bridge(&input[..]).unwrap();
    assert_eq!(
        trace.inspect().unwrap(),
        json!({"vt_bytes":36,"commits":0,"activity":0,"same_history_with_vt":0})
    );
    input.clear();
    write_frame(&mut input, br#"{"ok":{"unknown":true}}"#).unwrap();
    input.extend_from_slice(b"bytes");
    assert!(Trace::from_bridge(&input[..]).is_err());
    input.clear();
    write_frame(&mut input, br#"{"ok":{"activity":1,"compression":"zstd"}}"#).unwrap();
    input.extend_from_slice(b"already compressed");
    assert!(Trace::from_bridge(&input[..]).is_err());
}
