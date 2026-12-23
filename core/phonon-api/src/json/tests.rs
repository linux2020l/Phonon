//! The API by name: the JSON the shells read is the typed results' (a few shapes pinned
//! here; the Kotlin contract test checks the rest).

use super::*;

fn call(s: &Session, name: &str, args: Value, blobs: &[Vec<u8>]) -> Out {
    let v = args.as_array().unwrap().clone();
    s.call(name, &Args(&v), blobs).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn text(o: Out) -> String {
    match o {
        Out::Str(s) => s,
        Out::Bytes(_) => panic!("text expected"),
    }
}

fn obj(o: Out) -> serde_json::Map<String, Value> {
    match serde_json::from_str(&text(o)).unwrap() {
        Value::Object(m) => m,
        v => panic!("an object expected: {v}"),
    }
}

fn keys(m: &serde_json::Map<String, Value>) -> Vec<&str> {
    let mut k: Vec<&str> = m.keys().map(|k| k.as_str()).collect();
    k.sort();
    k
}

#[test]
fn file_build_and_signal_by_name() {
    let s = Session::new();
    let set = obj(call(&s, "encode_file", serde_json::json!(["a.txt", true, "air-16qam", false]), &[b"hello".to_vec()]));
    assert_eq!(keys(&set), ["bytes", "orig", "parts", "preview", "sent", "size_text"]);
    assert_eq!(set["preview"], "");
    let airtime: f64 = text(call(&s, "airtime", serde_json::json!(["air-16qam"]), &[])).parse().unwrap();
    let b = obj(call(&s, "build", serde_json::json!(["air-16qam", "auto", 0, -1.0, false, "", false, 0.0]), &[]));
    assert_eq!(keys(&b), ["airtime", "blocks", "depth", "rows", "text"]);
    // "auto" resolved: air-16qam's block needs >= 8 OFDM symbols (PROTOCOL 6.5)
    assert_eq!(b["depth"], 24);
    assert!((b["airtime"].as_f64().unwrap() - airtime).abs() < 1e-3);
    // the airtime with the build's own choices equals that build's airtime (the transmit
    // list shows the chosen modem's time with them)
    let air = |fec: &str| text(call(&s, "airtime", serde_json::json!(["air-16qam", fec, 0, -1.0]), &[])).parse::<f64>().unwrap();
    let b12 = obj(call(&s, "build", serde_json::json!(["air-16qam", "ldpc12", 0, -1.0, false, "", false, 0.0]), &[]));
    assert!((b12["airtime"].as_f64().unwrap() - air("ldpc12")).abs() < 1e-3);
    assert!((air("auto") - airtime).abs() < 1e-3);
    // M-FSK: only its own code (PROTOCOL 19)
    assert!(s.call("airtime", &Args(serde_json::json!(["fsk64", "ldpc23", 0, -1.0]).as_array().unwrap()), &[]).is_err());
    // rows: [obj, label, k, n]; blocks: [start, end, [[obj, esi], ...]]
    assert_eq!(b["rows"][0].as_array().unwrap().len(), 4);
    assert!(b["blocks"][0][2][0].is_array());
    // Send more: its blocks too, new packets only (each esi past the first round's N),
    // the last block inside its airtime
    let m = obj(call(&s, "build_more", serde_json::json!([1]), &[]));
    assert_eq!(keys(&m), ["airtime", "blocks", "text"]);
    let n0 = b["rows"][0][3].as_u64().unwrap();
    let mb = m["blocks"].as_array().unwrap();
    assert!(!mb.is_empty());
    assert!(mb.iter().flat_map(|x| x[2].as_array().unwrap()).all(|p| p[1].as_u64().unwrap() >= n0));
    assert!(mb.last().unwrap()[1].as_f64().unwrap() < m["airtime"].as_f64().unwrap());
    let o = obj(call(&s, "signal_open", serde_json::json!(["both", 0.5, false]), &[]));
    assert_eq!(keys(&o), ["frames", "seconds"]);
    match call(&s, "signal_read", serde_json::json!([480]), &[]) {
        Out::Bytes(b) => assert_eq!(b.len(), 480 * 4),
        Out::Str(_) => panic!("bytes expected"),
    }
    let e = s.call("no_such", &Args(&[]), &[]).err().unwrap();
    assert_eq!(e, "no such call: no_such");
}

#[test]
fn tables_by_name() {
    let s = Session::new();
    let choices: Vec<(String, String)> = serde_json::from_str(&text(call(&s, "modem_choices", serde_json::json!([]), &[]))).unwrap();
    assert!(choices.len() > 10 && choices.iter().any(|(m, _)| m == "air-16qam"));
    let fec = |m: &str| text(call(&s, "default_fec", serde_json::json!([m]), &[]));
    assert_eq!((fec("fsk64"), fec("sstv-m1"), fec("no-such")), ("ldpc12".into(), String::new(), String::new()));
    assert!(fec("air-16qam").starts_with("ldpc"));
    let p = obj(call(&s, "size_presets", serde_json::json!([]), &[]));
    assert_eq!(p["sizes"][0].as_object().map(keys), Some(vec!["box", "label", "name"]));
    let plan = obj(call(&s, "picture_plan", serde_json::json!([1920, 1080, "tiles", 0, 0, 640, 480]), &[]));
    assert_eq!(keys(&plan), ["layout", "preview_quality", "sent"]);
    assert_eq!(keys(plan["layout"].as_object().unwrap()),
               ["boxes", "cols", "first_tile", "height", "labels", "mode", "n_objects", "preview", "rows", "width"]);
    assert_eq!(text(call(&s, "key_info", serde_json::json!([]), &[])), "{}", "no home: no key");
}

#[test]
fn receivers_by_handle() {
    let s = Session::new();
    let (a, b) = (s.rx_new(), s.rx_new());
    assert_ne!(a, b);
    s.receiver(a).unwrap().feed(&vec![0.0; 4800]);
    let st = match s.rx_call(a, "status_json", &Args(&[serde_json::json!(-120.0)])).unwrap() {
        Out::Str(t) => serde_json::from_str::<Value>(&t).unwrap(),
        Out::Bytes(_) => panic!(),
    };
    assert_eq!(st["input"], "off", "{st}");
    assert!(st.get("labels").is_none(), "Phonon's lamps: no labels of their own");
    let parts = s.rx_call(b, "parts", &Args(&[])).ok().map(|o| text(o)).unwrap();
    assert_eq!(parts, r#"{"layout":null,"objects":{},"partial":{},"file":false,"file_image":false}"#);
    assert_eq!(text(s.rx_call(b, "file_info", &Args(&[])).unwrap()), "{}");
    s.rx_free(a);
    assert_eq!(s.rx_call(a, "receiving", &Args(&[])).err().unwrap(), "this receiver was closed");
    assert_eq!(text(s.rx_call(b, "receiving", &Args(&[])).unwrap()), "False");
}

#[test]
fn transmitters_by_handle() {
    let s = Session::new();
    let (a, b) = (s.tx_new(), s.tx_new());
    assert_ne!(a, b);
    let run = |h: i64, name: &str, args: Value, blobs: &[Vec<u8>]| s.tx_call(h, name, &Args(args.as_array().unwrap()), blobs);
    let file = serde_json::json!(["a.txt", true, "air-16qam", false]);
    let air = |h: i64| text(run(h, "airtime", serde_json::json!(["air-16qam"]), &[]).ok().unwrap()).parse::<f64>().unwrap();
    run(a, "encode_file", file.clone(), &[b"hello".to_vec()]).ok().unwrap();
    let before = air(a);
    // another transmitter's content does not touch this one's (bytes that do not compress)
    let mut x = 1u32;
    let noise: Vec<u8> = (0..20_000).map(|_| { x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (x >> 24) as u8 }).collect();
    run(b, "encode_file", file, &[noise]).ok().unwrap();
    assert_eq!(air(a), before);
    assert!(air(b) > before);
    s.tx_free(a);
    assert_eq!(run(a, "airtime", serde_json::json!(["air-16qam"]), &[]).err().unwrap(), "this transmitter was closed");
    assert!(air(b) > before);
}

/// Audit a3-4: a number too big for its field is an error (a width of 70000 went out as 4464).
#[test]
fn numbers_out_of_range_are_refused() {
    let s = Session::new();
    let set = |w: i64, mode: i64| s.call("set_picture", &Args(serde_json::json!([mode, w, 48, 1, 1]).as_array().unwrap()),
                                         &[vec![1; 50], vec![1; 50]]).err();
    assert!(set(64, 1).is_none());
    assert!(set(70_000, 1).unwrap().contains("70000"));
    assert!(set(-1, 1).is_some() && set(64, 257).is_some());
}
