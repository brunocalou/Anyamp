//! What the standard classes' methods do, called from scripts.

use super::{
    Command, Engine, Kind, PopItem,
    gui::{self, Tag},
};
use crate::wal::maki::{ObjId, Value, registry, value::atof};

fn s(args: &[Value], i: usize) -> String {
    args.get(i).map(Value::as_string).unwrap_or_default()
}

fn n(args: &[Value], i: usize) -> i32 {
    args.get(i).map_or(0, Value::as_int)
}

fn f(args: &[Value], i: usize) -> f64 {
    args.get(i).map_or(0.0, Value::as_f64)
}

fn b(args: &[Value], i: usize) -> bool {
    args.get(i).is_some_and(Value::as_bool)
}

fn o(args: &[Value], i: usize) -> Option<ObjId> {
    args.get(i).and_then(Value::as_obj)
}

fn time(ms: i32) -> String {
    let secs = ms.max(0) / 1000;
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn long_time(ms: i32) -> String {
    let secs = ms.max(0) / 1000;
    format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

fn utf16_slice(text: &str, start: i32, len: i32) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let total = units.len() as i32;
    if len == 0 || start >= total {
        return String::new();
    }
    let start = start.max(0);
    let end = if len < 0 { total } else { (start + len).min(total) };
    String::from_utf16_lossy(&units[start as usize..end as usize])
}

/// The text a text object shows now.
pub fn display_text(e: &Engine, id: ObjId) -> String {
    let Some(g) = e.gui(id) else { return String::new() };
    let mut out = if let Some(alt) = g.alt_text.as_ref().filter(|a| !a.is_empty()) {
        alt.clone()
    } else if let Some(t) = &g.text {
        t.clone()
    } else {
        let p = &e.player;
        let idle = p.status == 0 && p.title.is_empty();
        let display = g.get("display").to_ascii_lowercase();
        let fed = match display.as_str() {
            "" => None,
            "songname" | "songtitle" => Some(if p.title.is_empty() {
                "Anyamp".to_owned()
            } else {
                let mut t = if p.artist.is_empty() { p.title.clone() } else { format!("{} - {}", p.artist, p.title) };
                if g.flag("showlen", false) && p.length_ms > 0 {
                    t.push_str(&format!(" ({})", time(p.length_ms)));
                }
                t
            }),
            "songartist" => Some(p.artist.clone()),
            "songalbum" => Some(p.album.clone()),
            "songlength" => Some(if p.length_ms > 0 { time(p.length_ms) } else { String::new() }),
            "songinfo" | "songinfo_localise" => Some(if p.status == 0 { String::new() } else { p.info.clone() }),
            "songbitrate" => Some(if p.bitrate > 0 { p.bitrate.to_string() } else { String::new() }),
            "songsamplerate" => Some(if p.samplerate > 0 { (p.samplerate / 1000).to_string() } else { String::new() }),
            "time" | "timeelapsed" | "timeremaining" => {
                let remaining = display == "timeremaining"
                    || (display == "time" && e.store.get("time_remaining").is_some_and(|v| v == "1"));
                if p.status == 0 {
                    Some(match g.int("timeroffstyle", 0) {
                        1 => "00:00".into(),
                        2 => String::new(),
                        3 => "0:00:00".into(),
                        4 => " :  :  ".into(),
                        _ => "  :  ".into(),
                    })
                } else {
                    let ms = if remaining { (p.length_ms - p.position_ms).max(0) } else { p.position_ms };
                    let t = if g.flag("timerhours", false) { long_time(ms) } else { time(ms) };
                    let t = if t.len() < 5 && !g.flag("timerhours", false) { format!("{t:0>5}") } else { t };
                    Some(if remaining { format!("-{t}") } else { t })
                }
            }
            "pl_time" | "pe_info" => Some(String::new()),
            _ => None,
        };
        match fed {
            Some(t) if !(t.is_empty() && idle && display.starts_with("song")) => t,
            _ => g.param("text").or(g.param("default")).unwrap_or("").to_owned(),
        }
    };
    if g.flag("forceuppercase", false) || g.flag("forceupcase", false) {
        out = out.to_uppercase();
    } else if g.flag("forcelowercase", false) || g.flag("forcelocase", false) {
        out = out.to_lowercase();
    }
    out
}

fn gui_param(e: &Engine, id: ObjId, key: &str) -> i32 {
    e.gui(id).and_then(|g| g.param(key)).and_then(gui::parse_int).unwrap_or(0)
}

fn config_key(item: &str, name: &str) -> String {
    format!("cfg_{}_{}", item.to_ascii_lowercase(), name.to_ascii_lowercase())
}

/// Calls `name` (lower case), declared by `class`, on `o`.
pub fn call(e: &mut Engine, sc: u16, o: ObjId, class: &str, name: &str, a: &[Value]) -> Value {
    match class {
        "System" => system(e, sc, name, a),
        "Object" => match name {
            "getclassname" => Value::str(registry().names[e.class_of(o) as usize]),
            "getid" => Value::str(object_id(e, o)),
            _ => Value::Void,
        },
        "Container" => container(e, o, name, a),
        "Timer" => timer(e, o, name, a),
        "List" | "BitList" => list(e, o, name, a),
        "Map" => match name {
            "getvalue" | "getares" | "inregion" => Value::Int(0),
            _ => Value::Void,
        },
        "PopupMenu" => popup(e, o, name, a),
        "Config" | "ConfigItem" | "ConfigAttribute" | "WinampConfig" | "WinampConfigGroup" => config(e, sc, o, name, a),
        "PlEdit" => pledit(e, name, a),
        "PlDir" => match name {
            "getnumitems" => Value::Int(0),
            "getitemname" => Value::str(""),
            _ => Value::Void,
        },
        "Application" => match name {
            "getversionstring" => Value::str("5.66"),
            "getversionnumber" => Value::Int(5066),
            _ => Value::str(""),
        },
        _ => widget(e, sc, o, class, name, a),
    }
}

fn object_id(e: &Engine, o: ObjId) -> String {
    if let Some(g) = e.gui(o) {
        return g.id.clone();
    }
    if let Some(c) = e.container(o) {
        return c.id.clone();
    }
    String::new()
}

fn system(e: &mut Engine, sc: u16, name: &str, a: &[Value]) -> Value {
    let p = e.player.clone();
    match name {
        "getruntimeversion" => Value::Double(5.66),
        "getscriptgroup" => Value::Obj(e.script_group(sc)),
        "getparam" => Value::str(e.script_param(sc)),
        "getcontainer" => Value::Obj(gui::find_container(e, &s(a, 0))),
        "newdynamiccontainer" => {
            let c = gui::find_container(e, &s(a, 0));
            if let Some(c) = c {
                gui::build_container(e, c);
            }
            Value::Obj(c)
        }
        "newgroup" | "newgroupaslayout" => {
            let def = s(a, 0);
            Value::Obj(new_group(e, sc, &def))
        }
        "getskinname" => Value::str(&e.model.name),
        "gettoken" => {
            let text = s(a, 0);
            let sep = s(a, 1).chars().next().unwrap_or(',');
            Value::str(text.split(sep).nth(n(a, 2).max(0) as usize).unwrap_or(""))
        }
        "strmid" => Value::str(utf16_slice(&s(a, 0), n(a, 1), n(a, 2))),
        "strleft" => Value::str(utf16_slice(&s(a, 0), 0, n(a, 1).max(0))),
        "strright" => {
            let t = s(a, 0);
            let len = t.encode_utf16().count() as i32;
            let k = n(a, 1).clamp(0, len);
            Value::str(utf16_slice(&t, len - k, k))
        }
        "strsearch" => {
            let t = s(a, 0);
            Value::Int(t.find(&s(a, 1)).map_or(-1, |i| t[..i].encode_utf16().count() as i32))
        }
        "strlen" => Value::Int(s(a, 0).encode_utf16().count() as i32),
        "strupper" => Value::str(s(a, 0).to_uppercase()),
        "strlower" => Value::str(s(a, 0).to_lowercase()),
        "integertostring" => Value::str(n(a, 0).to_string()),
        "stringtointeger" => Value::Int(crate::wal::maki::value::atoi(&s(a, 0))),
        "floattostring" => {
            let digits = n(a, 1);
            Value::str(if digits <= 0 { format!("{:.0}", f(a, 0).trunc()) } else { format!("{:.*}", digits as usize, f(a, 0)) })
        }
        "stringtofloat" => Value::Float(atof(&s(a, 0)) as f32),
        "integertotime" => Value::str(time(n(a, 0))),
        "integertolongtime" => Value::str(long_time(n(a, 0))),
        "datetotime" | "datetolongtime" => Value::str(""),
        "gettimeofday" => Value::Int(time_of_day()),
        "getdate" => Value::Int((unix_now() / 1000.0) as i32),
        "random" => {
            let max = n(a, 0);
            Value::Int(if max <= 0 { 0 } else { (rand() % max as u64) as i32 })
        }
        "sin" => Value::Double(f(a, 0).sin()),
        "cos" => Value::Double(f(a, 0).cos()),
        "tan" => Value::Double(f(a, 0).tan()),
        "asin" => Value::Double(f(a, 0).asin()),
        "acos" => Value::Double(f(a, 0).acos()),
        "atan" => Value::Double(f(a, 0).atan()),
        "atan2" => Value::Double(f(a, 0).atan2(f(a, 1))),
        "pow" => Value::Double(f(a, 0).powf(f(a, 1))),
        "sqr" => Value::Double(f(a, 0) * f(a, 0)),
        "sqrt" => Value::Double(f(a, 0).sqrt()),
        "log10" => Value::Double(f(a, 0).log10()),
        "ln" => Value::Double(f(a, 0).ln()),
        "messagebox" => {
            e.commands.push(Command::Message(s(a, 0)));
            Value::Int(1)
        }
        "getprivatestring" => Value::str(e.store.get(&format!("{}_{}", s(a, 0), s(a, 1))).cloned().unwrap_or_else(|| s(a, 2))),
        "getprivateint" => Value::Int(
            e.store.get(&format!("{}_{}", s(a, 0), s(a, 1))).and_then(|v| gui::parse_int(v)).unwrap_or(n(a, 2)),
        ),
        "setprivatestring" | "setprivateint" => {
            e.store.insert(format!("{}_{}", s(a, 0), s(a, 1)), s(a, 2));
            e.store_dirty = true;
            Value::Void
        }
        "getpublicstring" => Value::str(e.store.get(&s(a, 0)).cloned().unwrap_or_else(|| s(a, 1))),
        "getpublicint" => Value::Int(e.store.get(&s(a, 0)).and_then(|v| gui::parse_int(v)).unwrap_or(n(a, 1))),
        "setpublicstring" | "setpublicint" => {
            e.store.insert(s(a, 0), s(a, 1));
            e.store_dirty = true;
            Value::Void
        }
        "translate" => Value::str(s(a, 0)),
        "iskeydown" => Value::Int(0),
        "getmouseposx" => Value::Int(e.mouse.0),
        "getmouseposy" => Value::Int(e.mouse.1),
        "isobjectvalid" => Value::bool(o(a, 0).is_some_and(|x| e.alive(x))),
        "getstatus" => Value::Int(p.status),
        "getposition" => Value::Int(p.position_ms),
        "getplayitemlength" => Value::Int(if p.length_ms > 0 { p.length_ms } else { -1 }),
        "seekto" => {
            e.commands.push(Command::Seek(n(a, 0)));
            Value::Void
        }
        "getvolume" => Value::Int(p.volume),
        "setvolume" => {
            let v = n(a, 0).clamp(0, 255);
            e.commands.push(Command::Volume(v));
            let mut np = e.player.clone();
            np.volume = v;
            gui::set_player(e, np);
            Value::Void
        }
        "getpan" => Value::Int(p.pan),
        "setpan" => {
            let v = n(a, 0).clamp(-127, 127);
            e.commands.push(Command::Pan(v));
            let mut np = e.player.clone();
            np.pan = v;
            gui::set_player(e, np);
            Value::Void
        }
        "getplayitemstring" => Value::str(&p.file),
        "getplayitemdisplaytitle" => Value::str(if p.artist.is_empty() { p.title.clone() } else { format!("{} - {}", p.artist, p.title) }),
        "getplayitemmetadatastring" => Value::str(match s(a, 0).to_ascii_lowercase().as_str() {
            "title" => p.title.clone(),
            "artist" => p.artist.clone(),
            "album" => p.album.clone(),
            "length" => p.length_ms.to_string(),
            _ => String::new(),
        }),
        "getsonginfotext" | "getsonginfotexttranslated" => Value::str(&p.info),
        "getleftvumeter" => Value::Int(p.vu.0),
        "getrightvumeter" => Value::Int(p.vu.1),
        "getvisband" => Value::Int(0),
        "geteqband" => Value::Int(p.eq_bands[n(a, 0).clamp(0, 9) as usize]),
        "seteqband" => {
            let band = n(a, 0).clamp(0, 9) as usize;
            let v = n(a, 1).clamp(-127, 127);
            e.commands.push(Command::EqBand(band, v));
            let mut np = e.player.clone();
            np.eq_bands[band] = v;
            gui::set_player(e, np);
            Value::Void
        }
        "geteqpreamp" => Value::Int(p.preamp),
        "seteqpreamp" => {
            let v = n(a, 0).clamp(-127, 127);
            e.commands.push(Command::Preamp(v));
            let mut np = e.player.clone();
            np.preamp = v;
            gui::set_player(e, np);
            Value::Void
        }
        "geteq" => Value::Int(p.eq_on as i32),
        "seteq" => {
            e.commands.push(Command::EqOn(n(a, 0) != 0));
            let mut np = e.player.clone();
            np.eq_on = n(a, 0) != 0;
            gui::set_player(e, np);
            Value::Void
        }
        "play" => push(e, Command::Play),
        "pause" => push(e, Command::Pause),
        "stop" => push(e, Command::Stop),
        "next" => push(e, Command::Next),
        "previous" => push(e, Command::Prev),
        "eject" => push(e, Command::Eject),
        "getdecodername" => Value::str("Anyamp"),
        "isappactive" => Value::Int(1),
        "isminimized" | "isvideo" | "isvideofullscreen" | "hasvideosupport" | "getalbumart" | "iskeydown2" => Value::Int(0),
        "isdesktopalphaavailable" | "istransparencyavailable" => Value::Int(1),
        "getviewportwidth" | "getviewportwidthfromguiobject" | "getmonitorwidthfromguiobject" | "getmonitorwidth" => Value::Int(1920),
        "getviewportheight" | "getviewportheightfromguiobject" | "getmonitorheightfromguiobject" | "getmonitorheight" => Value::Int(1080),
        "getviewportleft" | "getviewporttop" | "getviewportleftfromguiobject" | "getviewporttopfromguiobject"
        | "getmonitorleftfromguiobject" | "getmonitortopfromguiobject" => Value::Int(0),
        "navigateurl" | "navigateurlbrowser" => push(e, Command::OpenUrl(s(a, 0))),
        "triggeraction" => {
            let from = o(a, 0).unwrap_or(ObjId(0));
            gui::run_action(e, from, &s(a, 1), &s(a, 2));
            Value::Void
        }
        "showwindow" => {
            if let Some(c) = gui::find_container(e, &s(a, 0)) {
                gui::show_container(e, c, true);
                gui::refresh_toggles(e);
            }
            Value::Void
        }
        "hidewindow" | "hidenamedwindow" => {
            if let Some(c) = gui::find_container(e, &s(a, 0)) {
                gui::show_container(e, c, false);
                gui::refresh_toggles(e);
            }
            Value::Void
        }
        "isnamedwindowvisible" => {
            Value::bool(gui::find_container(e, &s(a, 0)).and_then(|c| e.container(c)).is_some_and(|c| c.visible))
        }
        "getplaylistindex" => Value::Int(0),
        "getplaylistlength" => Value::Int(0),
        "getcurrenttrackrating" => Value::Int(0),
        "urlencode" => Value::str(urlencoding::encode(&s(a, 0)).into_owned()),
        "removepath" => Value::str(s(a, 0).rsplit(['/', '\\']).next().unwrap_or("").to_owned()),
        "getpath" => {
            let t = s(a, 0);
            Value::str(t.rsplit_once(['/', '\\']).map(|(d, _)| d.to_owned()).unwrap_or_default())
        }
        "getextension" => Value::str(s(a, 0).rsplit_once('.').map(|(_, x)| x.to_owned()).unwrap_or_default()),
        "getdateyear" | "getdatemonth" | "getdateday" | "getdatedow" | "getdatedoy" | "getdatehour" | "getdatemin"
        | "getdatesec" | "getdatedst" => Value::Int(date_part(name, n(a, 0))),
        "minimizeapplication" => push(e, Command::Minimize),
        _ => Value::Int(0),
    }
}

fn push(e: &mut Engine, c: Command) -> Value {
    e.commands.push(c);
    Value::Void
}

fn unix_now() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
    }
}

fn time_of_day() -> i32 {
    use chrono::Timelike;
    let now = chrono::Local::now();
    (now.num_seconds_from_midnight() * 1000 + now.nanosecond() / 1_000_000) as i32
}

fn date_part(name: &str, t: i32) -> i32 {
    use chrono::{Datelike, TimeZone, Timelike};
    let Some(d) = chrono::Local.timestamp_opt(t as i64, 0).single() else { return 0 };
    match name {
        "getdateyear" => d.year() - 1900,
        "getdatemonth" => d.month0() as i32,
        "getdateday" => d.day() as i32,
        "getdatedow" => d.weekday().num_days_from_sunday() as i32,
        "getdatedoy" => d.ordinal0() as i32,
        "getdatehour" => d.hour() as i32,
        "getdatemin" => d.minute() as i32,
        "getdatesec" => d.second() as i32,
        _ => 0,
    }
}

fn rand() -> u64 {
    thread_local! {
        static SEED: std::cell::Cell<u64> = std::cell::Cell::new(unix_now() as u64 ^ 0x9E37_79B9_7F4A_7C15);
    }
    SEED.with(|s| {
        let mut x = s.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        s.set(x);
        x
    })
}

/// `System.newGroup`: a group not yet attached (`init` attaches it).
fn new_group(e: &mut Engine, sc: u16, def: &str) -> Option<ObjId> {
    let g = gui::new_detached(e, def)?;
    e.adopt(sc, g);
    Some(g)
}

fn container(e: &mut Engine, o: ObjId, name: &str, a: &[Value]) -> Value {
    match name {
        "show" => {
            gui::show_container(e, o, true);
            gui::refresh_toggles(e);
            Value::Void
        }
        "hide" | "close" => {
            gui::show_container(e, o, false);
            gui::refresh_toggles(e);
            Value::Void
        }
        "toggle" => {
            let shown = e.container(o).is_some_and(|c| c.visible);
            gui::show_container(e, o, !shown);
            gui::refresh_toggles(e);
            Value::Void
        }
        "switchtolayout" => {
            gui::switch_layout(e, o, &s(a, 0));
            Value::Void
        }
        "getlayout" => {
            gui::build_container(e, o);
            let id = s(a, 0);
            let found = e
                .container(o)
                .and_then(|c| c.layouts.iter().copied().find(|l| e.gui(*l).is_some_and(|g| g.id.eq_ignore_ascii_case(&id))));
            Value::Obj(found)
        }
        "getcurlayout" => Value::Obj(e.container(o).and_then(|c| c.layouts.get(c.current).copied())),
        "getnumlayouts" => Value::Int(e.container(o).map_or(0, |c| c.layouts.len() as i32)),
        "enumlayout" => Value::Obj(e.container(o).and_then(|c| c.layouts.get(n(a, 0) as usize).copied())),
        "getid" => Value::str(e.container(o).map(|c| c.id.clone()).unwrap_or_default()),
        "getname" => Value::str(e.container(o).map(|c| c.name.clone()).unwrap_or_default()),
        "isdynamic" => Value::Int(0),
        "setname" => {
            if let Some(c) = e.container_mut(o) {
                c.name = s(a, 0);
            }
            e.windows_dirty = true;
            Value::Void
        }
        _ => Value::Int(0),
    }
}

fn timer(e: &mut Engine, o: ObjId, name: &str, a: &[Value]) -> Value {
    let now = e.now;
    let Some(super::Obj { kind: Kind::Timer(t), .. }) = e.obj_mut(o) else { return Value::Int(0) };
    match name {
        "setdelay" => {
            t.delay = n(a, 0).max(1);
            if t.running {
                t.due = now + t.delay as f64;
            }
            Value::Void
        }
        "getdelay" => Value::Int(t.delay),
        "start" => {
            t.running = true;
            t.due = now + t.delay as f64;
            Value::Void
        }
        "stop" => {
            t.running = false;
            Value::Void
        }
        "isrunning" => Value::bool(t.running),
        "getskipped" => Value::Int(0),
        _ => Value::Int(0),
    }
}

fn list(e: &mut Engine, o: ObjId, name: &str, a: &[Value]) -> Value {
    let Some(super::Obj { kind: Kind::List(items), .. }) = e.obj_mut(o) else { return Value::Int(0) };
    match name {
        "additem" => {
            items.push(a.first().cloned().unwrap_or_default());
            Value::Void
        }
        "removeitem" => {
            let i = n(a, 0);
            if i >= 0 && (i as usize) < items.len() {
                items.remove(i as usize);
            }
            Value::Void
        }
        "enumitem" => items.get(n(a, 0).max(0) as usize).cloned().unwrap_or(Value::Int(0)),
        "getnumitems" => Value::Int(items.len() as i32),
        "removeall" => {
            items.clear();
            Value::Void
        }
        "finditem" | "finditem2" => {
            let needle = a.first().cloned().unwrap_or_default();
            Value::Int(items.iter().position(|x| x.equals(&needle)).map_or(-1, |i| i as i32))
        }
        // BitList.
        "getitem" => items.get(n(a, 0).max(0) as usize).cloned().unwrap_or(Value::Int(0)),
        "setitem" => {
            let i = n(a, 0).max(0) as usize;
            if items.len() <= i {
                items.resize(i + 1, Value::Int(0));
            }
            items[i] = Value::bool(b(a, 1));
            Value::Void
        }
        "setsize" => {
            items.resize(n(a, 0).max(0) as usize, Value::Int(0));
            Value::Void
        }
        "getsize" => Value::Int(items.len() as i32),
        _ => Value::Int(0),
    }
}

fn popup(e: &mut Engine, o: ObjId, name: &str, a: &[Value]) -> Value {
    let Some(super::Obj { kind: Kind::Popup(items), .. }) = e.obj_mut(o) else { return Value::Int(0) };
    match name {
        "addcommand" => {
            items.push(PopItem { id: n(a, 1), text: s(a, 0), checked: b(a, 2), disabled: b(a, 3), sub: None, separator: false });
            Value::Void
        }
        "addseparator" => {
            items.push(PopItem { id: -1, text: String::new(), checked: false, disabled: false, sub: None, separator: true });
            Value::Void
        }
        "addsubmenu" => {
            items.push(PopItem { id: -1, text: s(a, 1), checked: false, disabled: false, sub: a.first().and_then(Value::as_obj), separator: false });
            Value::Void
        }
        "checkcommand" => {
            let id = n(a, 0);
            for i in items.iter_mut().filter(|i| i.id == id) {
                i.checked = b(a, 1);
            }
            Value::Void
        }
        "disablecommand" => {
            let id = n(a, 0);
            for i in items.iter_mut().filter(|i| i.id == id) {
                i.disabled = b(a, 1);
            }
            Value::Void
        }
        "getnumcommands" => Value::Int(items.len() as i32),
        // A menu answers at once in a script; Anyamp cannot block, so the
        // menu is dismissed.
        "popatmouse" | "popatxy" => Value::Int(-1),
        _ => Value::Int(0),
    }
}

fn config(e: &mut Engine, sc: u16, o: ObjId, name: &str, a: &[Value]) -> Value {
    let class = |e: &Engine, name: &str| registry().class(name).max(0) + 0 * e.objs.len() as u16;
    let kind_item = match e.obj(o).map(|x| &x.kind) {
        Some(Kind::ConfigItem(i)) => Some(i.clone()),
        _ => None,
    };
    let kind_attr = match e.obj(o).map(|x| &x.kind) {
        Some(Kind::ConfigAttr(i, n)) => Some((i.clone(), n.clone())),
        _ => None,
    };
    let kind_group = match e.obj(o).map(|x| &x.kind) {
        Some(Kind::CfgGroup(g)) => Some(g.clone()),
        _ => None,
    };
    match name {
        "newitem" | "getitem" | "getitembyguid" => {
            let item = s(a, 0);
            let c = class(e, "ConfigItem");
            let id = e.create(c, Kind::ConfigItem(item));
            e.adopt(sc, id);
            Value::obj(id)
        }
        "newattribute" | "getattribute" => {
            let Some(item) = kind_item else { return Value::null() };
            let attr = s(a, 0);
            let key = config_key(&item, &attr);
            if name == "newattribute" && !e.store.contains_key(&key) {
                e.store.insert(key, s(a, 1));
            }
            let c = class(e, "ConfigAttribute");
            let id = e.create(c, Kind::ConfigAttr(item, attr));
            e.adopt(sc, id);
            Value::obj(id)
        }
        "getname" => Value::str(kind_item.unwrap_or_default()),
        "getguid" => Value::str(""),
        "getattributename" => Value::str(kind_attr.map(|(_, n)| n).unwrap_or_default()),
        "getparentitem" => Value::null(),
        "getdata" => {
            let Some((item, attr)) = kind_attr else { return Value::str("") };
            Value::str(e.store.get(&config_key(&item, &attr)).cloned().unwrap_or_default())
        }
        "setdata" => {
            let Some((item, attr)) = kind_attr else { return Value::Void };
            let key = config_key(&item, &attr);
            if e.store.get(&key).map(String::as_str) != Some(s(a, 0).as_str()) {
                e.store.insert(key, s(a, 0));
                e.store_dirty = true;
                // Every handle on this attribute hears of it.
                let same: Vec<ObjId> = (0..e.objs.len() as u32)
                    .map(ObjId)
                    .filter(|x| matches!(e.obj(*x).map(|x| &x.kind), Some(Kind::ConfigAttr(i, n)) if *i == item && *n == attr))
                    .collect();
                for h in same {
                    e.fire_named(h, "onDataChanged", &[]);
                }
            }
            Value::Void
        }
        "getgroup" => {
            let c = class(e, "WinampConfigGroup");
            let id = e.create(c, Kind::CfgGroup(s(a, 0)));
            e.adopt(sc, id);
            Value::obj(id)
        }
        "getbool" | "getint" | "getstring" => {
            let g = kind_group.unwrap_or_default();
            let v = e.store.get(&config_key(&g, &s(a, 0))).cloned().unwrap_or_default();
            match name {
                "getstring" => Value::str(v),
                "getbool" => Value::bool(gui::flag(&v, false)),
                _ => Value::Int(gui::parse_int(&v).unwrap_or(0)),
            }
        }
        "setbool" | "setint" | "setstring" => {
            let g = kind_group.unwrap_or_default();
            e.store.insert(config_key(&g, &s(a, 0)), s(a, 1));
            e.store_dirty = true;
            Value::Void
        }
        _ => Value::Int(0),
    }
}

fn pledit(e: &mut Engine, name: &str, a: &[Value]) -> Value {
    let _ = a;
    match name {
        "getnumtracks" => Value::Int(0),
        "getcurrentindex" => Value::Int(-1),
        "gettitle" | "getfilename" | "getmetadata" | "getextendedinfo" => Value::str(""),
        "getlength" => Value::str(""),
        "getrating" => Value::Int(0),
        "showcurrentlyplayingtrack" | "showtrack" => {
            e.commands.push(Command::OpenMain);
            Value::Void
        }
        _ => Value::Void,
    }
}

fn widget(e: &mut Engine, sc: u16, o: ObjId, class: &str, name: &str, a: &[Value]) -> Value {
    if e.gui(o).is_none() {
        return Value::Int(0);
    }
    match (class, name) {
        (_, "show") => {
            gui::set_visible(e, o, true);
            Value::Void
        }
        (_, "hide") => {
            gui::set_visible(e, o, false);
            Value::Void
        }
        (_, "isvisible") => Value::bool(e.gui(o).is_some_and(|g| g.visible)),
        (_, "getid") => Value::str(object_id(e, o)),
        (_, "getxmlparam") => {
            let key = s(a, 0).to_ascii_lowercase();
            Value::str(e.gui(o).and_then(|g| g.param(&key)).unwrap_or("").to_owned())
        }
        (_, "setxmlparam") => {
            gui::set_xml_param(e, o, &s(a, 0), &s(a, 1));
            Value::Void
        }
        (_, "getleft") => Value::Int(e.gui(o).map_or(0, |g| g.rect[0])),
        (_, "gettop") => Value::Int(e.gui(o).map_or(0, |g| g.rect[1])),
        (_, "getwidth") => Value::Int(e.gui(o).map_or(0, |g| g.rect[2])),
        (_, "getheight") => Value::Int(e.gui(o).map_or(0, |g| g.rect[3])),
        (_, "getguix") => Value::Int(gui_param(e, o, "x")),
        (_, "getguiy") => Value::Int(gui_param(e, o, "y")),
        (_, "getguiw") => Value::Int(gui_param(e, o, "w")),
        (_, "getguih") => Value::Int(gui_param(e, o, "h")),
        (_, "getguirelatx") => Value::Int(gui_param(e, o, "relatx")),
        (_, "getguirelaty") => Value::Int(gui_param(e, o, "relaty")),
        (_, "getguirelatw") => Value::Int(gui_param(e, o, "relatw")),
        (_, "getguirelath") => Value::Int(gui_param(e, o, "relath")),
        (_, "getautowidth") => Value::Int(gui::natural_size(e, o).0),
        (_, "getautoheight") => Value::Int(gui::natural_size(e, o).1),
        (_, "setalpha") => {
            gui::set_xml_param(e, o, "alpha", &n(a, 0).clamp(0, 255).to_string());
            Value::Void
        }
        (_, "getalpha") => Value::Int(e.gui(o).map_or(255, |g| g.alpha())),
        (_, "findobject") => Value::Obj(gui::find_object(e, o, &s(a, 0))),
        (_, "getobject") => {
            let id = s(a, 0);
            Value::Obj(e.gui(o).and_then(|g| g.children.iter().copied().find(|c| e.gui(*c).is_some_and(|x| x.id.eq_ignore_ascii_case(&id)))))
        }
        (_, "getnumobjects") => Value::Int(e.gui(o).map_or(0, |g| g.children.len() as i32)),
        (_, "enumobject") => Value::Obj(e.gui(o).and_then(|g| g.children.get(n(a, 0).max(0) as usize).copied())),
        (_, "getparent") => Value::Obj(e.gui(o).and_then(|g| g.parent)),
        (_, "getparentlayout") => Value::Obj(e.gui(o).and_then(|g| g.layout)),
        (_, "gettopparent") => {
            let mut at = o;
            while let Some(p) = e.gui(at).and_then(|g| g.parent) {
                at = p;
            }
            Value::obj(at)
        }
        (_, "islayout") => Value::bool(e.gui(o).is_some_and(|g| g.tag == Tag::Layout)),
        (_, "settargetx" | "settargety" | "settargetw" | "settargeth" | "settargeta") => {
            let i = match name {
                "settargetx" => 0,
                "settargety" => 1,
                "settargetw" => 2,
                "settargeth" => 3,
                _ => 4,
            };
            if let Some(g) = e.gui_mut(o) {
                g.targets[i] = Some(n(a, 0));
            }
            Value::Void
        }
        (_, "settargetspeed") => {
            let ms = ((f(a, 0) * 4.0).trunc() * 250.0).max(0.0);
            if let Some(g) = e.gui_mut(o) {
                g.speed_ms = ms;
                if let Some(an) = g.anim.as_mut() {
                    an.dur = ms;
                }
            }
            Value::Void
        }
        (_, "gototarget") => {
            gui::goto_target(e, o);
            Value::Void
        }
        (_, "canceltarget") => {
            if let Some(g) = e.gui_mut(o) {
                g.anim = None;
            }
            Value::Void
        }
        (_, "isgoingtotarget") => Value::bool(e.gui(o).is_some_and(|g| g.anim.is_some())),
        (_, "reversetarget") => Value::Void,
        (_, "resize") => {
            let Some(g) = e.gui(o) else { return Value::Void };
            let keep = |v: i32, cur: i32| if v == 0xFFFD { cur } else { v };
            let r = g.rect;
            gui::set_rect(e, o, keep(n(a, 0), r[0]), keep(n(a, 1), r[1]), keep(n(a, 2), r[2]), keep(n(a, 3), r[3]));
            e.fire_named(o, "onResize", &[Value::Int(n(a, 0)), Value::Int(n(a, 1)), Value::Int(n(a, 2)), Value::Int(n(a, 3))]);
            Value::Void
        }
        (_, "init") => {
            if let Some(parent) = o_arg(a) {
                attach(e, sc, o, parent);
            }
            Value::Void
        }
        (_, "sendaction") => {
            let mut at = e.gui(o).and_then(|g| g.parent);
            let mut args = a.to_vec();
            args.push(Value::obj(o));
            while let Some(p) = at {
                if e.listened(p) {
                    let r = e.fire_named(p, "onAction", &args);
                    return r;
                }
                at = e.gui(p).and_then(|g| g.parent);
            }
            Value::Int(0)
        }
        (_, "clienttoscreenx" | "clienttoscreeny" | "clienttoscreenw" | "clienttoscreenh" | "screentoclientx" | "screentoclienty") => {
            Value::Int(n(a, 0))
        }
        // Where the pointer is, over the object's box: ghosts (which take no
        // pointer, so never hover) too; skins poll it to show controls.
        (_, "ismouseoverrect") => Value::Int((e.gui(o).is_some_and(|g| g.hover) || gui::pointer_over(e, o)) as i32),
        (_, "bringtofront") => {
            if let Some(p) = e.gui(o).and_then(|g| g.parent)
                && let Some(pg) = e.gui_mut(p)
            {
                pg.children.retain(|c| *c != o);
                pg.children.push(o);
                e.touch(p);
            }
            Value::Void
        }
        (_, "bringtoback") => {
            if let Some(p) = e.gui(o).and_then(|g| g.parent)
                && let Some(pg) = e.gui_mut(p)
            {
                pg.children.retain(|c| *c != o);
                pg.children.insert(0, o);
                e.touch(p);
            }
            Value::Void
        }
        (_, "setenabled" | "setfocus" | "setregion" | "setregionfrommap" | "settooltip" | "setredrawonresize" | "snapadjust" | "redock" | "beforeredock" | "lockui" | "unlockui") => Value::Void,
        (_, "isactive" | "islayoutanimationsafe" | "istransparencysafe" | "isenabled") => Value::Int(1),
        (_, "getsnapadjusttop" | "getsnapadjustbottom" | "getsnapadjustleft" | "getsnapadjustright") => Value::Int(0),
        (_, "getscale") => Value::Double(1.0),
        (_, "setscale" | "center") => Value::Void,
        (_, "getcontainer") => Value::Obj(e.gui(o).and_then(|g| g.container)),
        // Buttons.
        (_, "getactivated" | "ischecked") => Value::bool(e.gui(o).is_some_and(|g| g.activated)),
        (_, "setactivated" | "setactivatednocallback" | "setchecked") => {
            let on = b(a, 0);
            if let Some(g) = e.gui_mut(o) {
                g.activated = on;
            }
            e.touch(o);
            if name == "setactivated" {
                e.fire_named(o, "onActivate", &[Value::bool(on)]);
            }
            Value::Void
        }
        (_, "leftclick") => {
            gui::click(e, o, false);
            Value::Void
        }
        (_, "rightclick") => {
            gui::click(e, o, true);
            Value::Void
        }
        (_, "getcurcfgval") => Value::Int(e.gui(o).map_or(0, |g| g.activated as i32)),
        // Sliders.
        ("Slider" | "Frame", "getposition") => Value::Int(e.gui(o).map_or(0, |g| g.pos)),
        ("Slider" | "Frame", "setposition") => {
            let Some(g) = e.gui(o) else { return Value::Void };
            let (lo, hi) = g.range();
            let pos = n(a, 0).clamp(lo.min(hi), hi.max(lo));
            if let Some(g) = e.gui_mut(o) {
                g.pos = pos;
            }
            e.touch(o);
            e.fire_named(o, "onSetPosition", &[Value::Int(pos)]);
            Value::Void
        }
        (_, "lock" | "unlock") => Value::Void,
        // Text.
        (_, "settext" | "setalternatetext") => {
            let text = s(a, 0).replace("\\n", "\n");
            let before = display_text(e, o);
            if let Some(g) = e.gui_mut(o) {
                if name == "settext" {
                    g.text = Some(text);
                } else {
                    g.alt_text = Some(text);
                }
            }
            e.touch(o);
            let after = display_text(e, o);
            if !before.eq_ignore_ascii_case(&after) && e.listened(o) {
                e.fire_named(o, "onTextChanged", &[Value::str(&after)]);
            }
            gui::relayout(e, o);
            Value::Void
        }
        (_, "gettext") => Value::str(display_text(e, o)),
        (_, "gettextwidth") => Value::Int(gui::natural_size(e, o).0),
        // Animated layers.
        (_, "play") => {
            let now = e.now;
            if let Some(g) = e.gui_mut(o) {
                g.playing = Some(now);
            }
            e.fire_named(o, "onPlay", &[]);
            Value::Void
        }
        (_, "pause") => {
            if let Some(g) = e.gui_mut(o) {
                g.playing = None;
            }
            e.fire_named(o, "onPause", &[]);
            Value::Void
        }
        (_, "stop") => {
            if let Some(g) = e.gui_mut(o) {
                g.playing = None;
            }
            e.fire_named(o, "onStop", &[]);
            Value::Void
        }
        (_, "isplaying") => Value::bool(e.gui(o).is_some_and(|g| g.playing.is_some())),
        (_, "gotoframe") => {
            if let Some(g) = e.gui_mut(o) {
                g.frame = n(a, 0).max(0);
            }
            e.touch(o);
            Value::Void
        }
        (_, "getcurframe") => Value::Int(e.gui(o).map_or(0, |g| g.frame)),
        (_, "getlength") => Value::Int(gui::anim_frames(e, o)),
        (_, "setspeed") => {
            gui::set_xml_param(e, o, "speed", &n(a, 0).to_string());
            Value::Void
        }
        (_, "setstartframe") => {
            gui::set_xml_param(e, o, "start", &n(a, 0).to_string());
            Value::Void
        }
        (_, "setendframe") => {
            gui::set_xml_param(e, o, "end", &n(a, 0).to_string());
            Value::Void
        }
        (_, "setautoreplay") => {
            gui::set_xml_param(e, o, "autoreplay", if b(a, 0) { "1" } else { "0" });
            Value::Void
        }
        // Vis.
        (_, "setmode") => {
            if let Some(g) = e.gui_mut(o) {
                g.vis_mode = n(a, 0);
            }
            e.touch(o);
            Value::Void
        }
        (_, "getmode") => Value::Int(e.gui(o).map_or(0, |g| g.vis_mode)),
        (_, "nextmode") => {
            if let Some(g) = e.gui_mut(o) {
                g.vis_mode = (g.vis_mode + 1) % 3;
            }
            e.touch(o);
            Value::Void
        }
        // Album art, browsers, lists: nothing to do.
        (_, "refresh" | "navigateurl" | "additem" | "deleteallitems" | "scrolltoitem" | "setfontsize") => Value::Void,
        (_, "isinvalid" | "isloading") => Value::Int(0),
        (_, "getfirstitemselected" | "getnextitemselected") => Value::Int(-1),
        (_, "getitemlabel") => Value::str(""),
        (_, "getnumchildren" | "getscroll") => Value::Int(0),
        (_, "enumchildren") => Value::null(),
        (_, "setscroll") => Value::Void,
        _ => {
            log::debug!("maki: {class}.{name} not implemented");
            Value::Int(0)
        }
    }
}

fn o_arg(a: &[Value]) -> Option<ObjId> {
    a.first().and_then(Value::as_obj)
}

/// `init(parent)`: attaches a group made by `newGroup`.
fn attach(e: &mut Engine, _sc: u16, g: ObjId, parent: ObjId) {
    gui::reparent(e, g, parent);
}
