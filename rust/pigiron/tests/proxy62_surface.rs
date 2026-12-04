//! Guest observations for PROXY-INTRINSICS-1, PROXY-TRAPS-1 and PROXY-CLASSIFY-1.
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

fn verify(source: &str) {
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
fn compartments_share_the_locked_proxy_and_reflect_inventory() {
    verify(
        r#"
        const peer = new Compartment().globalThis;
        const functionPrototype = Object.getPrototypeOf(function() {});
        function sameKeys(object, expected) {
            const actual = Reflect.ownKeys(object);
            if (actual.length !== expected.length) return false;
            for (let i=0; i<actual.length; i++) if (actual[i] !== expected[i]) return false;
            return true;
        }
        function fixed(object, name, value) {
            const d=Object.getOwnPropertyDescriptor(object, name);
            return d && d.value===value && !d.writable && !d.enumerable && !d.configurable;
        }
        function method(holder, name, length) {
            const f=holder[name];
            if (Object.getPrototypeOf(f)!==functionPrototype || Object.isExtensible(f)) return false;
            let rejected=false;
            try { Reflect.construct(function(){}, [], f); } catch(e) { rejected=e instanceof TypeError; }
            return rejected && fixed(holder,name,f) && sameKeys(f,['length','name']) &&
                fixed(f,'length',length) && fixed(f,'name',name);
        }
        const keys=['apply','construct','defineProperty','deleteProperty','get','getOwnPropertyDescriptor',
            'getPrototypeOf','has','isExtensible','ownKeys','preventExtensions','set','setPrototypeOf'];
        const lengths=[3,2,3,2,2,2,1,2,1,1,1,3,2];
        let ok=true;
        for(let i=0; i<keys.length; i++){
            ok=ok && method(Reflect,keys[i],lengths[i]) && peer.Reflect[keys[i]]===Reflect[keys[i]];
        }
        keys.push(Symbol.toStringTag);
        const objectKeys=['length','name','prototype','assign','create','defineProperties','defineProperty',
          'freeze','getOwnPropertyDescriptor','getOwnPropertyDescriptors','getOwnPropertyNames',
          'getOwnPropertySymbols','getPrototypeOf','isExtensible','isFrozen','isSealed','keys',
          'preventExtensions','seal','setPrototypeOf'];
        ok && peer!==globalThis && peer.Object===Object && peer.Proxy===Proxy && peer.Reflect===Reflect &&
            sameKeys(Reflect,keys) && sameKeys(Object,objectKeys) && sameKeys(Proxy,['length','name','revocable']) &&
            fixed(Reflect,Symbol.toStringTag,'Reflect') && fixed(globalThis,'Proxy',Proxy) &&
            fixed(Proxy,'name','Proxy') && fixed(Proxy,'length',2) && method(Proxy,'revocable',2) &&
            method(Object,'assign',2) && method(Object,'seal',1) && method(Object,'isSealed',1) &&
            Object.getPrototypeOf(Proxy)===functionPrototype && Object.getPrototypeOf(Reflect)===Object.prototype &&
            !Object.isExtensible(Reflect) && !Object.isExtensible(Proxy);
    "#,
    );
}

#[test]
fn creation_ignores_new_target_prototype_and_accepts_revoked_operands() {
    verify(
        r#"
        let reads=0;
        const alternate=new Proxy(function(){},{get(){reads++; throw 17;}});
        const t={value:41};
        const p=Reflect.construct(Proxy,[t,{}],alternate);
        let rejected=false;
        try {Proxy(t,{});} catch(e){rejected=e instanceof TypeError;}
        const pair=Proxy.revocable(t,{});
        const revoker=pair.revoke;
        const resultKeys=Reflect.ownKeys(pair);
        const revokeKeys=Reflect.ownKeys(revoker);
        const descriptor=Object.getOwnPropertyDescriptor(pair,'proxy');
        const name=Object.getOwnPropertyDescriptor(revoker,'name');
        const length=Object.getOwnPropertyDescriptor(revoker,'length');
        const first=revoker();
        const wrapped=new Proxy(pair.proxy,pair.proxy);
        const other=Proxy.revocable(pair.proxy,pair.proxy);
        reads===0 && p.value===41 && rejected && wrapped!==other.proxy && typeof wrapped==='object' &&
            resultKeys.length===2 && resultKeys[0]==='proxy' && resultKeys[1]==='revoke' &&
            Object.getPrototypeOf(pair)===Object.prototype && descriptor.value===pair.proxy &&
            descriptor.configurable && descriptor.enumerable && descriptor.writable &&
            revokeKeys.length===2 && revokeKeys[0]==='length' && revokeKeys[1]==='name' &&
            Object.getPrototypeOf(revoker)===Object.getPrototypeOf(function(){}) &&
            name.value==='' && name.configurable && !name.enumerable && !name.writable &&
            length.value===0 && length.configurable && !length.enumerable && !length.writable &&
            first===undefined && revoker()===undefined;
    "#,
    );
}

#[test]
fn all_thirteen_revoked_internal_methods_throw_before_handler_lookup() {
    verify(
        r#"
        let handlerReads=0;
        const handler=new Proxy({}, {get(){handlerReads++; throw 'trap lookup';}});
        const pair=Proxy.revocable(function(){},handler);
        const p=pair.proxy;
        pair.revoke();
        const ops=[
            ()=>Reflect.getPrototypeOf(p), ()=>Reflect.setPrototypeOf(p,null),
            ()=>Reflect.isExtensible(p), ()=>Reflect.preventExtensions(p),
            ()=>Reflect.getOwnPropertyDescriptor(p,'x'), ()=>Reflect.defineProperty(p,'x',{}),
            ()=>Reflect.has(p,'x'), ()=>Reflect.get(p,'x'), ()=>Reflect.set(p,'x',1),
            ()=>Reflect.deleteProperty(p,'x'), ()=>Reflect.ownKeys(p),
            ()=>Reflect.apply(p,null,[]), ()=>Reflect.construct(p,[])
        ];
        let count=0;
        for(let i=0;i<ops.length;i++) {
            try {ops[i]();} catch(e){if(e instanceof TypeError) count++;else throw e;}
        }
        count===13 && handlerReads===0 && typeof p==='function';
    "#,
    );
}

#[test]
fn reflect_methods_dispatch_to_the_same_handler_with_the_guest_arguments() {
    verify(include_str!("support/proxy62/reflect-dispatch.js"));
}
