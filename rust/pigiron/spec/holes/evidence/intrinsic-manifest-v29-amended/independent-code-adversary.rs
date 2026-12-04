#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashSet};
use pigiron_intrinsic_manifest_v28 as old;
use pigiron_intrinsic_manifest_v29 as new;
use new::{Dispatch as D, GlobalValue, Key, OwnProperty, Property, Value};

const OBJECT: &str = "length name prototype assign create defineProperties defineProperty freeze getOwnPropertyDescriptor getOwnPropertyDescriptors getOwnPropertyNames getOwnPropertySymbols getPrototypeOf isExtensible isFrozen isSealed keys preventExtensions seal setPrototypeOf";
const REFLECT: [(&str,u64);13] = [
    ("apply",3), ("construct",2), ("defineProperty",3), ("deleteProperty",2),
    ("get",2), ("getOwnPropertyDescriptor",2), ("getPrototypeOf",1), ("has",2),
    ("isExtensible",1), ("ownKeys",1), ("preventExtensions",1), ("set",3),
    ("setPrototypeOf",2),
];

fn additions() -> BTreeMap<String, u64> {
    let mut out = BTreeMap::from([
        ("Proxy".into(),2),("Proxy.revocable".into(),2),("Object.assign".into(),2),
        ("Object.isSealed".into(),1),("Object.seal".into(),1),
    ]);
    for (key, arity) in REFLECT {
        let name = format!("Reflect.{key}");
        if !["apply","construct","ownKeys"].contains(&key) {
            out.insert(name, arity);
        }
    }
    out
}

fn lift_value(v: old::Value) -> Value {
    match v {
        old::Value::Object(id) => Value::Object(new::Id::from_v28(id)),
        old::Value::NumberBits(bits) => Value::NumberBits(bits),
        old::Value::String(text) => Value::String(text),
        old::Value::Undefined => Value::Undefined,
        old::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn lift_row(r: &old::OwnProperty) -> OwnProperty {
    let property = match r.property {
        old::Property::Accessor {get,set} => Property::Accessor {
            get: get.map(new::Id::from_v28), set: set.map(new::Id::from_v28)
        },
        old::Property::Data {value,writable} => Property::Data {
            value: lift_value(value), writable
        },
    };
    OwnProperty {key:r.key, enumerable:r.enumerable, configurable:r.configurable, property}
}

fn locked(row: &OwnProperty, key: Key, value: Value) -> bool {
    *row == OwnProperty {key, enumerable:false, configurable:false,
        property: Property::Data {value, writable:false} }
}

fn verdict(passed: bool) -> Result<(), &'static str> {
    if passed { Ok(()) } else { Err("specgraph assertion") }
}

// check: INTRINSIC-PROXY-ID-1, INTRINSIC-PROXY-LIFT-1, INTRINSIC-PROXY-OBJECT-1, INTRINSIC-PROXY-SHAPE-1, INTRINSIC-PROXY-REFLECT-1, INTRINSIC-PROXY-GLOBALS-1
#[test]
fn full_metadata() -> Result<(), &'static str> {
    let adds = additions();
    let mut names: Vec<_> = old::objects().iter().map(|id| id.name()).chain(adds.keys().map(String::as_str)).collect();
    names.sort_unstable();
    verdict(new::PROFILE == "locked-realm-bootstrap-v29" && names.len() == 249 &&
        new::objects().iter().map(|id|id.name()).eq(names) &&
        new::objects().iter().copied().collect::<HashSet<_>>().len()==249 &&
        new::symbols() == old::symbols() && new::symbols().len() == 13)?;
    let mut inherited_rows = 0;
    for prior in old::objects().iter().copied() {
        let id = new::Id::from_v28(prior);
        let (a,b) = (old::object(prior),new::object(id));
        verdict(id.as_v28() == Some(prior) && new::intrinsic(prior.name()) == Some(id) &&
            old::intrinsic(prior.name()) == Some(prior) &&
            b.prototype == a.prototype.map(new::Id::from_v28) &&
            b.call == a.call && b.construct == a.construct && b.extensible == a.extensible &&
            new::scalar_slot(id) == old::scalar_slot(prior))?;
        let retained = b.own.iter().filter(|row| {
            !matches!(row.key,Key::String(name) if adds.contains_key(&format!("{}.{name}",prior.name())))
        });
        verdict(retained.copied().eq(a.own.iter().map(lift_row)))?;
        for row in a.own {
            let prior_query = match row.key {
                Key::String(key) => old::own_string(prior, &key.encode_utf16().collect::<Vec<_>>()),
                Key::Symbol(key) => old::own_symbol(prior,key),
            };
            verdict(prior_query == Some(row))?;
            inherited_rows += 1;
        }
    }
    for (name,arity) in &adds {
        let id = new::intrinsic(name).ok_or("specgraph assertion")?;
        let desc = new::object(id);
        let (owner,key) = name.split_once('.').unwrap_or(("", name));
        let proxy = owner.is_empty();
        verdict(id.name().as_bytes() == name.as_bytes() && id.as_v28().is_none() && old::intrinsic(name).is_none() &&
            desc.prototype == new::intrinsic("Function.prototype") && !desc.extensible &&
            new::scalar_slot(id).is_none() && desc.own.len() == if proxy {3} else {2})?;
        verdict(locked(&desc.own[0],Key::String("length"),Value::NumberBits((*arity as f64).to_bits())) &&
            locked(&desc.own[1],Key::String("name"),Value::String(
                if proxy {"Proxy"} else { match new::object(id).own[1].property {
                    Property::Data {value:Value::String(s), ..} if s==key => s,
                    _ => return Err("specgraph assertion"),
                }}
            )))?;
        if proxy {
            verdict(desc.call==D::ThrowTypeError && desc.construct==D::Native &&
                locked(&desc.own[2], Key::String("revocable"),Value::Object(new::intrinsic("Proxy.revocable").ok_or("specgraph assertion")?)))?;
        } else {
            verdict(desc.call==D::Native && desc.construct==D::Absent)?;
            let owner = new::intrinsic(owner).ok_or("specgraph assertion")?;
            let row = new::own_string(owner,&key.encode_utf16().collect::<Vec<_>>()).ok_or("specgraph assertion")?;
            verdict(locked(row,row.key,Value::Object(id)))?;
        }
    }
    let object = new::object(new::intrinsic("Object").ok_or("specgraph assertion")?);
    verdict(object.own.iter().map(|r|r.key).eq(OBJECT.split_whitespace().map(Key::String)))?;
    let reflect = new::object(new::intrinsic("Reflect").ok_or("specgraph assertion")?);
    let tag = new::symbol("toStringTag").ok_or("specgraph assertion")?;
    verdict(reflect.own.len()==14 && locked(&reflect.own[13],Key::Symbol(tag),Value::String("Reflect")))?;
    for ((key,arity),row) in REFLECT.iter().zip(reflect.own) {
        let method = new::intrinsic(&format!("Reflect.{key}")).ok_or("specgraph assertion")?;
        let desc = new::object(method);
        verdict(locked(row,Key::String(key),Value::Object(method)) && desc.call==D::Native &&
            desc.construct==D::Absent && locked(&desc.own[0],Key::String("length"),Value::NumberBits((*arity as f64).to_bits())) &&
            locked(&desc.own[1],Key::String("name"),Value::String(key)))?;
    }
    let globals = new::initial_globals();
    verdict(globals.len()==33 && globals.windows(3).any(|r|[r[0].name,r[1].name,r[2].name]==["Promise","Proxy","RangeError"]))?;
    for global in globals {
        if global.name == "Proxy" {
            verdict(global.value == GlobalValue::Static(Value::Object(new::intrinsic("Proxy").ok_or("specgraph assertion")?)) &&
                !global.writable && !global.enumerable && !global.configurable)?;
        }
    }
    for (a,b) in old::initial_globals().iter().zip(globals.iter().filter(|g|g.name!="Proxy")) {
        let expected = match a.value {
            old::GlobalValue::Static(v) => GlobalValue::Static(lift_value(v)),
            old::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            old::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        };
        verdict(b.name==a.name && b.value==expected && b.configurable==a.configurable &&
            b.enumerable==a.enumerable && b.writable==a.writable)?;
    }
    eprintln!("inherited own rows: {inherited_rows}");
    Ok(())
}

fn next(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

// check: INTRINSIC-PROXY-QUERY-1, INTRINSIC-PROXY-GLOBALS-1, INTRINSIC-PROXY-LIFT-1
#[test]
fn differential_queries() -> Result<(), &'static str> {
    let ids = new::objects();
    let names: BTreeMap<_,_> = old::objects().iter().map(|&id|(id.name().to_owned(),new::Id::from_v28(id)))
        .chain(additions().into_keys().map(|name| {
            let id = new::intrinsic(&name).unwrap();
            (name,id)
        })).collect();
    let keys: Vec<_> = ids.iter().flat_map(|&id|new::object(id).own.iter().filter_map(|p|
        if let Key::String(k)=p.key {Some(k)} else {None})).collect::<HashSet<_>>().into_iter().collect();
    let mut keys = keys;
    keys.sort_unstable();
    let baseline: Vec<_> = ids.iter().map(|&id|new::object(id).own.iter().filter_map(|row|
        if let Key::String(key)=row.key {Some((key.encode_utf16().collect::<Vec<_>>(),row))} else {None})
        .collect::<BTreeMap<_,_>>()).collect();
    let globals: Vec<_> = new::initial_globals().iter().map(|g|g.name).collect();
    let mut seed = 0x67a8_ecb2_0860_efd5;
    for (i,&owner) in ids.iter().enumerate() {
        for key in &keys {
            let units: Vec<_> = key.encode_utf16().collect();
            verdict(new::own_string(owner,&units)==baseline[i].get(&units).copied())?;
        }
        for &symbol in old::symbols() {
            verdict(new::symbol(symbol.name())==Some(symbol) &&
                new::own_symbol(owner,symbol)==new::object(owner).own.iter().find(|r|r.key==Key::Symbol(symbol)))?;
        }
    }
    let variants = ['\0','\u{feff}','\u{0085}','\u{200d}','\u{10000}','\u{0130}','é','P','s','.','_','\u{10ffff}'];
    let strings: Vec<_> = names.keys().collect();
    for n in 0..500_000 {
        let group = n%3;
        let nameset: &[&str] = if group == 1 {&keys} else {&globals};
        let sample = if group==0 {strings[next(&mut seed) as usize%strings.len()].as_str()}
            else {nameset[next(&mut seed) as usize%nameset.len()]};
        let mut chars: Vec<_> = sample.chars().collect();
        let at = next(&mut seed) as usize % chars.len();
        let replacement = variants[next(&mut seed) as usize % variants.len()];
        match next(&mut seed)%6 {
            0 => {chars.insert(at,replacement);},
            1 => {chars[at]=replacement;},
            2 => {chars.remove(at);},
            3 => {chars[at]=chars[at].to_ascii_lowercase();},
            4 => {chars.push(replacement);},
            _ => {}
        }
        let input: String = chars.into_iter().collect();
        if group==0 {
            verdict(new::intrinsic(&input)==names.get(&input).copied())?;
        } else {
            let mut utf16: Vec<_> = input.encode_utf16().collect();
            if next(&mut seed)%6 == 0 {
                let at = next(&mut seed) as usize % (utf16.len()+1);
                utf16.insert(at, 0xd800 + (next(&mut seed)%0x800) as u16);
            }
            if group==1 {
                let i = next(&mut seed) as usize % ids.len();
                verdict(new::own_string(ids[i],&utf16)==baseline[i].get(&utf16).copied())?;
            } else {
                verdict(new::is_protected(&utf16)==(utf16==[80,114,111,120,121] || old::is_protected(&utf16)))?;
            }
        }
    }
    eprintln!("owner crosses = {} string, {} symbol; differential probes = 500000",ids.len()*keys.len(),ids.len()*old::symbols().len());
    Ok(())
}

// check: INTRINSIC-PROXY-QUERY-1, INTRINSIC-PROXY-GLOBALS-1
#[test]
fn threaded_repeated_and_large_lookups() -> Result<(), &'static str> {
    let gate = std::sync::Barrier::new(12);
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..12).map(|_| scope.spawn(|| {
            gate.wait();
            let proxy = new::intrinsic("Proxy").ok_or("specgraph assertion")?;
            let recipe = new::initial_globals();
            let desc = new::object(proxy);
            let keys = new::objects();
            for _ in 0..1_000 {
                let queried = new::own_string(proxy,&[114,101,118,111,99,97,98,108,101]).ok_or("specgraph assertion")?;
                verdict(std::ptr::eq(desc,new::object(proxy)) &&
                    std::ptr::eq(recipe,new::initial_globals()) &&
                    std::ptr::eq(keys,new::objects()) &&
                    std::ptr::eq(queried,&desc.own[2]))?;
            }
            Ok(())
        })).collect();
        for t in threads { t.join().map_err(|_| "specgraph assertion")??; }
        Ok(())
    })?;
    for suffix in [0, 0xfeff, 0xd800, 0xdc00, 0xffff] {
        let mut name = vec![80,114,111,120,121];
        name.resize(1024 * 1024,suffix);
        verdict(!new::is_protected(&name))?;
        let owner = new::intrinsic("Proxy").ok_or("specgraph assertion")?;
        name[..6].copy_from_slice(&[108,101,110,103,116,104]);
        verdict(new::own_string(owner,&name).is_none())?;
    }
    for name in ["", "Proxy.revoker", "Proxy.prototype", "Reflect.toStringTag", "Reflect.Symbol.toStringTag"] {
        verdict(new::intrinsic(name).is_none())?;
    }
    let reflect = new::intrinsic("Reflect").ok_or("specgraph assertion")?;
    for key in ["toStringTag", "Symbol.toStringTag", "@@toStringTag"] {
        verdict(new::own_string(reflect,&key.encode_utf16().collect::<Vec<_>>()).is_none())?;
    }
    Ok(())
}
