//! Guest-observable integrity and copy operations through Proxy objects.
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

#[allow(dead_code)]
#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::ScriptProfile,
    store::{MemoryStore, Store},
    vm::create_proxy_compartment,
};

fn check(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(
        &mut group,
        ScriptProfile::Proxy62,
        source,
        script_oracle::Outcome::Value(Value::Bool(true)),
    );
}

#[test]
fn freeze_traps_observe_partial_transition_and_accessor_shape() {
    check(
        r#"
        let trace = '';
        const t = {x:3, get y(){throw 42;}};
        const h = {
          preventExtensions(o){ trace += 'p'; return Reflect.preventExtensions(o); },
          ownKeys(o){ trace += 'k'; return ['y','x']; },
          getOwnPropertyDescriptor(o,k){ trace += 'd' + k; return Reflect.getOwnPropertyDescriptor(o,k); },
          defineProperty(o,k,d){
            trace += 'f' + k + ('writable' in d ? 'w' : 'a');
            return k !== 'x' && Reflect.defineProperty(o,k,d);
          }
        };
        const obj = new Proxy(t,h);
        let threw = false;
        try {Object.freeze(obj);} catch(e){threw = e instanceof TypeError;}
        const order = trace;
        threw && order === 'pkdyfyadxfxw' && !Object.isExtensible(t) &&
          !Reflect.getOwnPropertyDescriptor(t,'y').configurable &&
          Reflect.getOwnPropertyDescriptor(t,'x').configurable &&
          !Object.isFrozen(obj) && trace === order + 'kdydx';
    "#,
    );
}

#[test]
fn seal_and_test_seal_preserve_writability_and_trap_order() {
    check(
        r#"
        let trace = '';
        const t = {a:1};
        const obj = new Proxy(t, {
          preventExtensions(o){trace+='p'; return Reflect.preventExtensions(o);},
          isExtensible(o){trace+='i'; return Reflect.isExtensible(o);},
          ownKeys(o){trace+='k'; return ['a'];},
          getOwnPropertyDescriptor(o,k){trace+='d'; return Reflect.getOwnPropertyDescriptor(o,k);},
          defineProperty(o,k,d){trace+='f'; return !('writable' in d) && Reflect.defineProperty(o,k,d);}
        });
        Object.seal(obj) === obj && trace === 'pkf' &&
          Object.isSealed(obj) && trace === 'pkfikd' &&
          !Object.isFrozen(obj) && trace === 'pkfikdikd' &&
          Object.seal(3) === 3 && Object.isSealed(null);
    "#,
    );
}

#[test]
fn assign_observes_each_live_descriptor_and_stops_at_a_refused_set() {
    check(
        r#"
        const sym=Symbol('k');
        const raw={a:1,b:2};
        raw[sym]=3;
        let trace='';
        const source=new Proxy(raw, {
          ownKeys(o){trace+='k';return ['a','b',sym];},
          getOwnPropertyDescriptor(o,k){trace+=k===sym?'S':'d'+k;return Reflect.getOwnPropertyDescriptor(o,k);},
          get(o,k,r){trace+=k===sym?'G':'g'+k;if(k==='a')delete o.b;return Reflect.get(o,k,r);}
        });
        const dest={};
        const target=new Proxy(dest,{set(o,k,v){trace+=k===sym?'X':'s'+k;
          return k!==sym && Reflect.set(o,k,v);}});
        let threw=false;
        try {Object.assign(target,null,source,{later:true});} catch(e){threw=e instanceof TypeError;}
        const box=Object.assign('y',{z:9});
        threw && trace==='kdagasadbSGX' &&
          dest.a===1 && !('b' in dest) && !('later' in dest) &&
          box[0]==='y' && box.z===9 && Object.assign(dest)===dest;
    "#,
    );
}

#[test]
fn spread_and_rest_filter_live_descriptors_in_trap_order() {
    check(
        r#"
        let trace='';
        const sym=Symbol('s');
        const t={a:1,b:2};
        t[sym]=4;
        const src=new Proxy(t,{
          ownKeys(){trace+='k';return [sym,'b','a'];},
          getOwnPropertyDescriptor(o,k){trace+=k===sym?'S':'d'+k;return Reflect.getOwnPropertyDescriptor(o,k);},
          get(o,k,r){ trace+=k===sym?'G':'g'+k; if(k===sym)delete o.b;return Reflect.get(o,k,r);}
        });
        const copy={...src};
        const first=trace;
        trace='';
        const {a,...rest}=src;
        first==='kSGdbdaga' && copy[sym]===4 && copy.a===1 && !('b' in copy) &&
          a===1 && rest[sym]===4 && !('a' in rest) && trace==='gakSGdb';
    "#,
    );
}

#[test]
fn bulk_descriptor_collection_finishes_before_definitions_start() {
    check(
        r#"
        let trace='';
        const src=new Proxy({a:{value:3},b:{value:4}},{
          ownKeys(o){trace+='k';return ['b','a'];},
          getOwnPropertyDescriptor(o,k){trace+='d'+k;return Reflect.getOwnPropertyDescriptor(o,k);},
          get(o,k,r){trace+='g'+k;return Reflect.get(o,k,r);}
        });
        const described=Object.getOwnPropertyDescriptors(src);
        const first=trace;
        trace='';
        const out=new Proxy({},{
          defineProperty(o,k,d){trace+='f'+k;return Reflect.defineProperty(o,k,d);}
        });
        Object.defineProperties(out,src)===out && first==='kdbda' &&
          described.b.value.value===4 && trace==='kdbgbdagafbfa' && out.a===3 && out.b===4;
    "#,
    );
}

#[test]
fn json_uses_proxy_key_order_and_reviver_definition_or_deletion() {
    check(
        r#"
        let trace='';
        const src=new Proxy({x:1,y:2},{
          ownKeys(){trace+='k';return ['y','x'];},
          getOwnPropertyDescriptor(o,k){trace+='d'+k;return Reflect.getOwnPropertyDescriptor(o,k);},
          get(o,k,r){if(k!=='toJSON')trace+='g'+k;return Reflect.get(o,k,r);}
        });
        const text=JSON.stringify(src);
        const first=trace;
        trace='';
        const dst=new Proxy({x:1,y:2},{
          ownKeys(){trace+='k';return ['x','y'];},
          defineProperty(o,k,d){trace+='f'+k;return false;},
          deleteProperty(o,k){trace+='z'+k;return false;}
        });
        const pair=JSON.parse('[0,0]',function(k,v){
          if(k==='0')this[1]=dst;
          if(k==='x')return 99;
          if(k==='y')return undefined;
          return v;
        });
        text==='{"y":2,"x":1}' && first==='kdydxgygx' && trace==='kfxzy' &&
            pair[1]===dst && dst.x===1 && dst.y===2;
    "#,
    );
}

#[test]
fn public_class_field_uses_exotic_definition_with_standard_attributes() {
    check(
        r#"
        let seen='';
        const field=Symbol('field');
        const receiver=new Proxy({}, {
          defineProperty(t,k,d) {
            seen += k===field && d.writable && d.configurable && d.enumerable ? 'v':'!';
            return Reflect.defineProperty(t,k,d);
          }
        });
        class Base {constructor(){return receiver;}}
        class Child extends Base { [field]=17; }
        new Child()===receiver && seen==='v' && receiver[field]===17;
    "#,
    );
}
