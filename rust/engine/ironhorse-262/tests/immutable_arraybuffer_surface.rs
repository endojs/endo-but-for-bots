//! Oracle-backed coverage for the immutable ArrayBuffer proposal surface.

use ironhorse_262::{dual_run, Agreement};

fn agrees(source: &str) {
    let run = dual_run(source).expect("the XS oracle machine must start");
    assert_eq!(
        run.agreement,
        Agreement::BothComplete,
        "`{source}` must complete on both engines: {run:?}",
    );
    assert!(
        run.result_agrees,
        "`{source}` diverged: oracle={:?} ironhorse={:?}",
        run.oracle_result, run.ironhorse_result,
    );
}

#[test]
fn immutable_arraybuffer_members_have_the_same_shape_as_xs() {
    for source in [
        "['immutable','sliceToImmutable','transferToImmutable'].map(function(k){var d=Object.getOwnPropertyDescriptor(ArrayBuffer.prototype,k);return k+':'+typeof(d.get||d.value)+':'+(d.value?d.value.length:0)+':'+d.enumerable+':'+d.configurable}).join('|')",
        "var b=new ArrayBuffer(3);var i=b.transferToImmutable();[b.detached,i.immutable,i.byteLength,Object.isExtensible(i)].join()",
        "var b=new Uint8Array([1,2,3]).buffer;var i=b.sliceToImmutable(1);var v=new Uint8Array(i);[b.detached,i.immutable,v.length,v[0],v[1]].join()",
        "var i=new ArrayBuffer(1).transferToImmutable();var v=new Uint8Array(i);var a=Reflect.set(v,0,7);var b=Reflect.defineProperty(v,'0',{value:7});[a,b,v[0]].join()",
        "var i=new ArrayBuffer(1).transferToImmutable();var v=new Uint8Array(i);[Object.freeze(i)===i,Object.isFrozen(i),Object.freeze(v)===v,Object.isFrozen(v)].join()",
    ] {
        agrees(source);
    }
}
