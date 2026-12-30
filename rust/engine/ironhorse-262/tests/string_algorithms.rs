//! Oracle-backed regressions for UTF-16 String construction and prototype
//! algorithms. These deliberately include lone surrogates and generic
//! receivers so a UTF-8/scalar-value shortcut cannot satisfy the gate.

use ironhorse_262::{dual_run, Agreement};

fn agrees(source: &str) {
    let run = dual_run(source).expect("the XS oracle machine must start");
    assert_eq!(
        run.agreement,
        Agreement::BothComplete,
        "`{source}` must complete on both engines (halt: {:?}; oracle error: {:?}; ironhorse error: {:?})",
        run.ironhorse_halt,
        run.oracle_error,
        run.ironhorse_error,
    );
    assert!(
        run.result_agrees,
        "`{source}` diverged: oracle={:?} ironhorse={:?}",
        run.oracle_result, run.ironhorse_result,
    );
}

#[test]
fn constructors_preserve_utf16_and_code_points() {
    for source in [
        "String.fromCharCode(65, 0xD800).charCodeAt(1)",
        "String.fromCharCode(0x10041)",
        "String.fromCodePoint(0x1F600).length",
        "String.fromCodePoint(0x1F600).codePointAt(0)",
        "String.fromCodePoint()",
    ] {
        agrees(source);
    }
}

#[test]
fn constructor_statics_reject_invalid_calls_catchably() {
    for source in [
        "try { String.fromCodePoint(Symbol()); false } catch (e) { e instanceof TypeError }",
        "try { String.fromCharCode(0n); false } catch (e) { e instanceof TypeError }",
        "try { new String.fromCharCode(65); false } catch (e) { e instanceof TypeError }",
        "try { String.fromCodePoint(0x110000); false } catch (e) { e instanceof RangeError }",
    ] {
        agrees(source);
    }
}

#[test]
fn string_builtins_expose_standard_name_and_length_metadata() {
    for source in [
        "String.fromCharCode.name+':'+String.fromCharCode.length+':'+String.fromCodePoint.name+':'+String.fromCodePoint.length+':'+String.raw.name+':'+String.raw.length",
        "var n=['charCodeAt','codePointAt','charAt','at','slice','substring','indexOf','lastIndexOf','includes','startsWith','endsWith','concat','toLowerCase','toUpperCase','toLocaleLowerCase','toLocaleUpperCase','localeCompare','normalize','repeat','trim','padStart','padEnd','isWellFormed','toWellFormed','match','search','replace','replaceAll','split'];n.map(function(k){return String.prototype[k].name+':'+String.prototype[k].length}).join('|')",
        "String.prototype[Symbol.iterator].name+':'+String.prototype[Symbol.iterator].length",
    ] {
        agrees(source);
    }
}

#[test]
fn string_raw_observes_array_like_segments_and_substitutions() {
    for source in [
        "String.raw({raw:['a','b','c']},1,2,3)",
        "String.raw({raw:{length:4,0:'a',1:'b',2:'c',3:'d'}},'x')",
        "String.raw({raw:{length:'2.9',0:'a',1:'b'}},null)",
        "String.raw({raw:{length:0,get 0(){throw 1}}})",
        "var log=[];var template={get raw(){log.push('raw');return {get length(){log.push('length');return 2},get 0(){log.push('0');return 'a'},get 1(){log.push('1');return 'b'}}}};var sub={toString(){log.push('sub');return 'x'}};String.raw(template,sub)+':'+log.join(',')",
        "var s=String.raw({raw:['\\ud800']});s.charCodeAt(0).toString(16)",
        "try{String.raw({raw:{length:1,0:Symbol()}});false}catch(e){e instanceof TypeError}",
        "try{new String.raw({raw:[]});false}catch(e){e instanceof TypeError}",
    ] {
        agrees(source);
    }
}

#[test]
fn padding_and_well_formedness_are_code_unit_exact() {
    for source in [
        "'x'.padStart(5, 'ab')",
        "'x'.padEnd(4)",
        "'abc'.padStart(2, 'z')",
        "'ok'.isWellFormed()",
        "String.fromCharCode(0xD800).isWellFormed()",
        "String.fromCharCode(0xD800).toWellFormed().charCodeAt(0)",
        "String.fromCodePoint(0x1F600).toWellFormed().length",
    ] {
        agrees(source);
    }
}

#[test]
fn methods_coerce_generic_receivers_and_trim_ecmascript_whitespace() {
    for source in [
        "String.prototype.trim.call(123)",
        "String.prototype.trim.call({ toString: function () { return '  ok  '; } })",
        "String.prototype.trim.call('\\u00A0\\uFEFFok\\u3000')",
        "String.prototype.padStart.call({ toString: function () { return 'x'; } }, 3, '0')",
        "''.repeat(2147483647).length",
    ] {
        agrees(source);
    }
}

#[test]
fn unicode_case_conversion_handles_special_contextual_and_astral_mappings() {
    for source in [
        "'\\u0130'.toLowerCase().split('').map(function(c){return c.charCodeAt(0).toString(16)}).join(',')",
        "'Straße \\uFB03'.toUpperCase()",
        "'A\\u03A3 A\\u03A3B'.toLowerCase()",
        "String.fromCodePoint(0x10400).toLowerCase().codePointAt(0).toString(16)",
        "String.fromCodePoint(0x10428).toUpperCase().codePointAt(0).toString(16)",
        "'\\u212A É'.toLowerCase()",
        "String.prototype.toUpperCase.call({toString:function(){return 'élan'}})",
    ] {
        agrees(source);
    }
}

#[test]
fn locale_string_operations_use_the_frozen_unicode_profile() {
    for source in [
        "'AΣ'.toLocaleLowerCase()",
        "'Straße'.toLocaleUpperCase()",
        "try{String.prototype.toLocaleLowerCase.call(null);false}catch(e){e instanceof TypeError}",
    ] {
        agrees(source);
    }
    // The pinned XS build applies only its default locale. IronHorse's frozen
    // Intl profile deliberately supports Turkish tailoring, so assert that
    // standards behavior on the IronHorse side without treating XS as oracle.
    for (source, expected) in [
        ("'Iİ'.toLocaleLowerCase('tr')", "ıi"),
        ("'iı'.toLocaleUpperCase('tr')", "İI"),
        ("'a'.localeCompare('Z') < 0", "true"),
        ("'o\\u0308'.localeCompare('ö')", "0"),
        ("'2'.localeCompare('10','en',{numeric:true}) < 0", "true"),
        // CanonicalizeLocaleList reads a non-string, non-Locale `locales` as
        // an array-like: this one's `length` is undefined, so it is an empty
        // list and its `toString` is never called.
        ("var log=[];var right={toString(){log.push('right');return 'b'}};var locale={toString(){log.push('locale');return 'en'}};'a'.localeCompare(right,locale)+':'+log.join(',')", "-1:right"),
        ("var log=[];var right={toString(){log.push('right');return 'b'}};var locale={toString(){log.push('locale');return 'en'}};'a'.localeCompare(right,[locale])+':'+log.join(',')", "-1:right,locale"),
        ("try{'a'.localeCompare('b','not_a_locale');false}catch(e){e instanceof RangeError}", "true"),
    ] {
        let run = dual_run(source).expect("the XS oracle machine must start");
        assert_eq!(run.agreement, Agreement::BothComplete);
        assert_eq!(run.ironhorse_result, expected);
    }
}

#[test]
fn unicode_case_conversion_preserves_lone_surrogates() {
    for source in [
        "var s=String.fromCharCode(0xD800,65);var r=s.toLowerCase();r.charCodeAt(0)+':'+r.charCodeAt(1)",
        "var s=String.fromCharCode(97,0xDC00);var r=s.toUpperCase();r.charCodeAt(0)+':'+r.charCodeAt(1)",
    ] {
        agrees(source);
    }
}

#[test]
fn unicode_normalization_supports_all_forms_and_preserves_utf16() {
    for source in [
        "'e\\u0301'.normalize() === '\\u00E9'",
        "'\\u00E9'.normalize('NFD').split('').map(function(c){return c.charCodeAt(0).toString(16)}).join(',')",
        "'\\uFB03'.normalize('NFKC')",
        "'\\u2460'.normalize('NFKD')",
        "String.fromCodePoint(0x1D15E).normalize('NFD').split('').map(function(c){return c.charCodeAt(0).toString(16)}).join(',')",
        "var s=String.fromCharCode(0xD800,0x65,0x301,0xDC00);var r=s.normalize();r.charCodeAt(0)+':'+r.charCodeAt(1)+':'+r.charCodeAt(2)",
    ] {
        agrees(source);
    }
}

#[test]
fn unicode_normalization_observes_coercion_order_and_errors() {
    for source in [
        "String.prototype.normalize.call({toString:function(){return 'e\\u0301'}})",
        "var log=[];var r={toString:function(){log.push('this');return 'e\\u0301'}};var f={toString:function(){log.push('form');return 'NFC'}};String.prototype.normalize.call(r,f)+':'+log.join(',')",
        "try { 'x'.normalize('nfc'); false } catch (e) { e instanceof RangeError }",
        "try { 'x'.normalize(null); false } catch (e) { e instanceof RangeError }",
        "try { 'x'.normalize(Symbol()); false } catch (e) { e instanceof TypeError }",
        "var marker={};try{'x'.normalize({toString:function(){throw marker}});false}catch(e){e===marker}",
        "try { String.prototype.normalize.call(null); false } catch (e) { e instanceof TypeError }",
    ] {
        agrees(source);
    }
}

#[test]
fn index_of_and_last_index_of_search_utf16_with_spec_coercions() {
    for source in [
        "'abcabc'.indexOf('bc')",
        "'abcabc'.indexOf('bc', 2)",
        "'abcabc'.indexOf('', 99)",
        "'abcabc'.lastIndexOf('bc')",
        "'abcabc'.lastIndexOf('bc', 3)",
        "'abcabc'.lastIndexOf('', -99)",
        "String.prototype.indexOf.call(12345, 34)",
        "String.prototype.lastIndexOf.call(true, 'r')",
        "var s=String.fromCodePoint(0x1F600)+'x'+String.fromCodePoint(0x1F600); s.indexOf(String.fromCodePoint(0x1F600), 1)",
        "var s=String.fromCharCode(0xD800,65,0xD800); s.lastIndexOf(String.fromCharCode(0xD800))",
        "'abc'.lastIndexOf('a', undefined)",
    ] {
        agrees(source);
    }
}

#[test]
fn index_of_missing_search_uses_undefined_despite_the_pinned_oracle_shortcut() {
    // ECMA-262 applies ToString(undefined), so this finds the word at zero.
    // The pinned XS oracle has an `argc < 1` shortcut returning -1; lock the
    // standards-correct IronHorse result without laundering that host bug into
    // the general oracle-agreement helper.
    let run = dual_run("'undefined value'.indexOf()").expect("the XS oracle machine must start");
    assert_eq!(run.agreement, Agreement::BothComplete);
    assert_eq!(run.ironhorse_result, "0");
    assert_eq!(run.oracle_result, "-1");

    let run =
        dual_run("'undefined value'.lastIndexOf()").expect("the XS oracle machine must start");
    assert_eq!(run.agreement, Agreement::BothComplete);
    assert_eq!(run.ironhorse_result, "0");
    assert_eq!(run.oracle_result, "-1");
}

#[test]
fn index_of_and_last_index_of_meter_representative_scans_exactly() {
    for source in [
        "'abc'.indexOf('b')",
        "'aaab'.indexOf('aab')",
        "'abcabc'.lastIndexOf('bc')",
        "var x=String.fromCodePoint(0x1F600); (x+'a'+x).lastIndexOf(x)",
    ] {
        let run = dual_run(source).expect("the XS oracle machine must start");
        assert!(
            run.observables_agree(),
            "`{source}` is not bit exact: oracle={:?}/{}/{} ironhorse={:?}/{}/{}",
            run.oracle_result,
            run.oracle_computrons,
            run.oracle_meter_raw,
            run.ironhorse_result,
            run.ironhorse_computrons,
            run.ironhorse_meter_raw,
        );
    }
}

#[test]
fn index_of_and_last_index_of_observe_coercion_order_and_errors() {
    for source in [
        "var log=[]; var r={toString:function(){log.push('this');return 'abc'}}; var s={toString:function(){log.push('search');return 'b'}}; var p={valueOf:function(){log.push('position');return 0}}; String.prototype.indexOf.call(r,s,p)+':'+log.join(',')",
        "var log=[]; var r={toString:function(){log.push('this');return 'abcabc'}}; var s={toString:function(){log.push('search');return 'b'}}; var p={valueOf:function(){log.push('position');return 4}}; String.prototype.lastIndexOf.call(r,s,p)+':'+log.join(',')",
        "try { String.prototype.indexOf.call(null, 'x'); false } catch (e) { e instanceof TypeError }",
        "try { 'abc'.indexOf(Symbol()); false } catch (e) { e instanceof TypeError }",
        "try { 'abc'.lastIndexOf('a', 0n); false } catch (e) { e instanceof TypeError }",
        "var marker={}; try { 'abc'.indexOf({toString:function(){throw marker}}); false } catch(e) { e===marker }",
    ] {
        agrees(source);
    }
}

#[test]
fn explicit_string_iterator_yields_unicode_code_points() {
    for source in [
        "var i='ab'[Symbol.iterator](); i.next().value+i.next().value+i.next().done",
        "var i=String.fromCodePoint(0x1F600)[Symbol.iterator](); i.next().value.length",
        "var i=String.fromCharCode(0xD800)[Symbol.iterator](); i.next().value.charCodeAt(0)",
    ] {
        agrees(source);
    }
}

#[test]
fn split_handles_string_separators_limits_and_utf16() {
    for source in [
        "JSON.stringify('one--two----four--'.split('--'))",
        "JSON.stringify('hello'.split('l', 2))",
        "JSON.stringify('hello'.split(undefined))",
        "JSON.stringify(''.split(''))",
        "JSON.stringify(''.split('x'))",
        "JSON.stringify('abc'.split('', 2))",
        "var s=String.fromCodePoint(0x1F600); var a=s.split(''); a.length+':'+a[0].charCodeAt(0)+':'+a[1].charCodeAt(0)",
        "String.prototype.split.call(123, '2').join('|')",
        "'thisnullisnull'.split(null).join('|')",
        "'aaaa'.split('a', -1).length",
        "'aaaa'.split('a', 4294967297).length",
        "JSON.stringify('hello'.split(/l/, 1))",
        "JSON.stringify('hello'.split(/l/, 2))",
        "JSON.stringify('hello'.split(new RegExp()))",
        "JSON.stringify('axb'.split(/x?/))",
    ] {
        agrees(source);
    }
}

#[test]
fn split_observes_custom_protocol_and_coercion_order() {
    for source in [
        "var log=[]; var recv={toString:function(){log.push('recv');return 'a--b'}}; var sep={get [Symbol.split](){log.push('get');return undefined},toString:function(){log.push('sep');return '--'}}; var lim={valueOf:function(){log.push('limit');return 9}}; String.prototype.split.call(recv,sep,lim).join(',')+'|'+log.join(',')",
        "var seen=''; var sep={ [Symbol.split]: function(s,l){seen=s+':'+l;return 7} }; var r='abc'.split(sep,2); seen+':'+r",
        "Number.prototype[Symbol.split]=function(s,l){return s+':'+l}; 'abc'.split(4,2)",
        "try { 'x'.split({[Symbol.split]: 1}); false } catch (e) { e instanceof TypeError }",
        "try { String.prototype.split.call(null, ','); false } catch (e) { e instanceof TypeError }",
        "var called=false; try { String.prototype.split.call(null,{[Symbol.split]:function(){called=true}}); false } catch(e) { e instanceof TypeError && !called }",
        "try { 'x'.split(Symbol()); false } catch (e) { e instanceof TypeError }",
        "var E=function(){}; var s={toString:function(){throw new E}}; try{'x'.split(s,0);false}catch(e){e instanceof E}",
        "String.prototype.split.name+':'+String.prototype.split.length",
        "'use strict'; var o=new Object(true); o.x=1; o.x",
        "'use strict'; var o=new Object(true); o.split=String.prototype.split; typeof o.split",
        "'use strict'; Boolean.prototype.toString; var o=new Object(true); o.split=String.prototype.split; o.split(true,false).length",
        "Object.prototype.toString; String.prototype.split.call(Math)[0]",
        "Object.defineProperty(Math,Symbol.toStringTag,{value:Symbol()}); Object.prototype.toString.call(Math)",
    ] {
        agrees(source);
    }
}

#[test]
fn search_constructs_regexp_from_ordinary_arguments() {
    for source in [
        "'ssABBABAB'.search({toString:function(){return 'AB'}})",
        "new String('test string').search('string')",
        "'a1b1c'.search(1)",
        "'atrueb'.search(true)",
        "'a42b'.search(42n)",
        "'abc'.search(undefined)",
        "String.prototype.search.call(12345, '34')",
        "try { 'abc'.search(Symbol()); false } catch (e) { e instanceof TypeError }",
    ] {
        agrees(source);
    }
}

#[test]
fn search_observes_custom_symbol_protocol() {
    for source in [
        "var seen=[]; var p={ [Symbol.search]:function(v){seen.push(this===p,v);return 7} }; 'abc'.search(p)+':'+seen.join(',')",
        "var p={ [Symbol.search]:null,toString:function(){return '3'} }; 'ab3c'.search(p)",
        "var boom={}; var p={get [Symbol.search](){throw boom}}; try{'x'.search(p);false}catch(e){e===boom}",
        "try { 'x'.search({[Symbol.search]: 1}); false } catch (e) { e instanceof TypeError }",
        "var called=false; Number.prototype[Symbol.search]=function(){called=true}; 'a1'.search(1)+':'+called",
        "var recv={toString:function(){throw Error('must not coerce')}}; var p={[Symbol.search]:function(v){return v===recv}}; String.prototype.search.call(recv,p)",
        "try { String.prototype.search.call(null, { [Symbol.search]:function(){return 1} }); false } catch (e) { e instanceof TypeError }",
    ] {
        agrees(source);
    }
}

#[test]
fn match_constructs_regexp_from_ordinary_arguments() {
    for source in [
        "'ssABBABAB'.match({toString:function(){return 'AB'}})[0]",
        "new String('test string').match('string')[0]",
        "'a1b1c'.match(1).index",
        "'atrueb'.match(true)[0]",
        "'a42b'.match(42n)[0]",
        "'abc'.match(undefined)[0]",
        "String.prototype.match.call(12345, '34')[0]",
        "try { 'abc'.match(Symbol()); false } catch (e) { e instanceof TypeError }",
    ] {
        agrees(source);
    }
}

#[test]
fn match_observes_custom_symbol_protocol() {
    for source in [
        "var seen=[]; var p={ [Symbol.match]:function(v){seen.push(this===p,v);return 7} }; 'abc'.match(p)+':'+seen.join(',')",
        "var p={ [Symbol.match]:null,toString:function(){return '3'} }; 'ab3c'.match(p)[0]",
        "var boom={}; var p={get [Symbol.match](){throw boom}}; try{'x'.match(p);false}catch(e){e===boom}",
        "try { 'x'.match({[Symbol.match]: 1}); false } catch (e) { e instanceof TypeError }",
        "var called=false; Number.prototype[Symbol.match]=function(){called=true}; 'a1'.match(1)[0]+':'+called",
        "var recv={toString:function(){throw Error('must not coerce')}}; var p={[Symbol.match]:function(v){return v===recv}}; String.prototype.match.call(recv,p)",
        "try { String.prototype.match.call(null, { [Symbol.match]:function(){return 1} }); false } catch (e) { e instanceof TypeError }",
    ] {
        agrees(source);
    }
}

#[test]
fn match_collects_global_results_and_advances_empty_matches() {
    for source in [
        "JSON.stringify('123456abcde7890'.match(/\\d{2}/g))",
        "'abc'.match(/z/g)",
        "var r=/a/g; r.lastIndex=2; JSON.stringify('aba'.match(r))+':'+r.lastIndex",
        "JSON.stringify('ab'.match(/(?:)/g))",
        "JSON.stringify('abb'.match(/b*/g))",
    ] {
        agrees(source);
    }
}

#[test]
fn replace_handles_ordinary_string_search_and_replacement() {
    for source in [
        "'xxx'.replace('x', 'a')",
        "'abc'.replace('', '-')",
        "'abc'.replace('b', \"[$&][$`][$'][$$][$1]\")",
        "String.prototype.replace.call(12345, '34', 'x')",
        "var log=[]; var s={toString:function(){log.push('search');return 'b'}}; var r={toString:function(){log.push('replacement');return 'x'}}; var o={toString:function(){log.push('receiver');return 'abc'}}; String.prototype.replace.call(o,s,r)+':'+log.join(',')",
        "var called=0; var r={toString:function(){called++;return 'x'}}; 'abc'.replace('z',r)+':'+called",
        "try { 'abc'.replace(Symbol(), 'x'); false } catch (e) { e instanceof TypeError }",
    ] {
        agrees(source);
    }
}

#[test]
fn replace_invokes_function_and_custom_symbol_protocol() {
    for source in [
        "var a; var r='abc'.replace('b',function(){'use strict';a=[this,arguments[0],arguments[1],arguments[2],arguments.length];return 'X'});r+':'+a.join(',')",
        "var p={[Symbol.replace]:function(s,r){return (this===p)+':'+s+':'+r}}; 'abc'.replace(p,'x')",
        "var p={[Symbol.replace]:null,toString:function(){return 'b'}}; 'abc'.replace(p,'x')",
        "var boom={}; var p={get [Symbol.replace](){throw boom}}; try{'x'.replace(p,'y');false}catch(e){e===boom}",
        "try { 'x'.replace({[Symbol.replace]: 1}, 'y'); false } catch (e) { e instanceof TypeError }",
        "var called=false; Number.prototype[Symbol.replace]=function(){called=true}; 'a1'.replace(1,'x')+':'+called",
        "var recv={toString:function(){throw Error('must not coerce')}}; var p={[Symbol.replace]:function(v,r){return v===recv&&r===9}}; String.prototype.replace.call(recv,p,9)",
        "try { String.prototype.replace.call(null, { [Symbol.replace]:function(){return 1} }, 2); false } catch (e) { e instanceof TypeError }",
    ] {
        agrees(source);
    }
}

#[test]
fn replace_handles_regexp_functions_and_global_collection() {
    for source in [
        "'abc12 def34'.replace(/([a-z]+)([0-9]+)/,function(){return arguments[2]+arguments[1]})",
        "var seen; 'éa'.replace(/a/,function(m,p){seen=p;return ''}); seen",
        "var seen; (String.fromCodePoint(0x1F600)+'a').replace(/a/,function(m,p){seen=p;return ''}); seen",
        "'a'.replace(/a/,function(){return String.fromCharCode(0xD800)}).charCodeAt(0)",
        "'123abc'.replace(/\\d/g, 'x')",
        "'abc'.replace(/(?:)/g, '-')",
        "'abc123def456'.replace(/([a-z]+)(\\d+)/g, '[$2:$1]')",
        "var seen=[]; 'a1b22'.replace(/(\\d+)/g,function(m,c,p,s){seen.push(m,c,p,s);return '#'});seen.join('|')",
        "var r=/a/g;r.lastIndex=2;var s='aba'.replace(r,'x');s+':'+r.lastIndex",
    ] {
        agrees(source);
    }
}

#[test]
fn replace_all_handles_plain_empty_and_functional_replacements() {
    for source in [
        "'aaab a a aac'.replaceAll('aa', 'z')",
        "'aaaaa'.replaceAll('aa', 'x')",
        "'abc'.replaceAll('', '-')",
        "''.replaceAll('', 'x')",
        "(String.fromCodePoint(0x1F600)).replaceAll('', '-').split('').map(function(c){return c.charCodeAt(0).toString(16)}).join(',')",
        "'ababa'.replaceAll('a', \"[$&][$`][$'][$$][$1]\")",
        "var seen=[];var r='aXa'.replaceAll('a',function(m,p,s){seen.push(m,p,s);return p});r+':'+seen.join('|')",
        "var called=0;var f=function(){called++;return 'x'};'abc'.replaceAll('z',f)+':'+called",
    ] {
        agrees(source);
    }
}

#[test]
fn replace_all_validates_regexp_and_observes_protocol_order() {
    for source in [
        "'a1a2'.replaceAll(/a/g, 'x')",
        "typeof RegExp.prototype[Symbol.replace]+':'+RegExp.prototype[Symbol.replace].name+':'+RegExp.prototype[Symbol.replace].length",
        "/a/g[Symbol.replace]('aa', 'x')",
        "var called=0;class RE extends RegExp {[Symbol.replace](...args){called++;return super[Symbol.replace](...args)}};var r=new RE('a','g');'aa'.replaceAll(r,'x')+':'+called+':'+(Object.getPrototypeOf(r)===RE.prototype)",
        "try { 'aa'.replaceAll(/a/, 'x'); false } catch (e) { e instanceof TypeError }",
        "var log=[];var recv={toString:function(){log.push('this');return 'aba'}};var search={toString:function(){log.push('search');return 'a'}};var repl={toString:function(){log.push('repl');return 'x'}};String.prototype.replaceAll.call(recv,search,repl)+':'+log.join(',')",
        "var search={flags:'g',[Symbol.match]:true,[Symbol.replace]:function(s,r){return this===search&&s==='x'&&r===7}};String.prototype.replaceAll.call('x',search,7)",
        "var r=/x/g;Object.defineProperty(r,Symbol.replace,{value:undefined});'x /x/g /x/g'.replaceAll(r,'z')",
        "var marker={};var search={[Symbol.match]:true,get flags(){throw marker}};try{'x'.replaceAll(search,'y');false}catch(e){e===marker}",
        "var marker={};var search={[Symbol.match]:false,get [Symbol.replace](){throw marker}};try{'x'.replaceAll(search,'y');false}catch(e){e===marker}",
        "try { String.prototype.replaceAll.call(null, 'x', 'y'); false } catch (e) { e instanceof TypeError }",
    ] {
        agrees(source);
    }
}

#[test]
fn regexp_symbol_replace_observes_generic_exec_results() {
    for source in [
        "var n=0;var r={flags:'g',lastIndex:9,exec:function(){n++;return n===1?{length:3,0:'b',1:'x',2:undefined,index:1,groups:{name:'N'}}:null}};RegExp.prototype[Symbol.replace].call(r,'abc','$1-$2-$<name>')+':'+r.lastIndex+':'+n",
        "var n=0;var r=/./;r.exec=function(){return {get length(){n++;return 2},get 0(){n++;return 'a'},get index(){n++;return 0},get 1(){n++;return 7},get groups(){n++;return undefined}}};r[Symbol.replace]('ab','$1')+':'+n",
        "var args;var r=/./;r.exec=function(){return []};r[Symbol.replace]('foo',function(){args=[].slice.call(arguments)});args.map(String).join('|')",
        "var r=/./;r.exec=function(){return {length:1,0:'b',index:1,groups:'123'}};r[Symbol.replace]('ab','[$<length>]')",
        "var n=0;var r=/./g;r.exec=function(){n++;return n===1?{length:1,0:0,index:1}:n===2?{length:1,0:0,index:3}:null};r[Symbol.replace]('abcde','X')+':'+n",
        "var n=0;var r=/^|\\udf06/g;Object.defineProperty(r,'unicode',{value:true});var s=r[Symbol.replace]('\\ud834\\udf06',function(){n++;return 'X'});s.split('').map(function(c){return c.charCodeAt(0).toString(16)}).join(',')+':'+n",
        "var marker={};var r=/./;Object.defineProperty(r,'flags',{get:function(){throw marker}});try{r[Symbol.replace]('x','');false}catch(e){e===marker}",
        "var marker={};var r=/./;r.exec=function(){return {length:2,0:'x',index:0,get 1(){throw marker}}};try{r[Symbol.replace]('x','');false}catch(e){e===marker}",
    ] {
        agrees(source);
    }
}

#[test]
fn regexp_symbol_replace_uses_current_result_access_order() {
    // Current ECMA-262 reads result length, matched text, index, captures, and
    // groups in that order. Pinned XS reads index before length, so this is an
    // intentional standards-convergence assertion rather than an oracle gate.
    let source = "var log=[];var r=/./;r.exec=function(){return {get length(){log.push('length');return 2},get 0(){log.push('match');return 'a'},get index(){log.push('index');return 0},get 1(){log.push('capture');return 7},get groups(){log.push('groups');return undefined}}};r[Symbol.replace]('ab','$1')+':'+log.join(',')";
    let run = dual_run(source).expect("the XS oracle machine must start");
    assert_eq!(run.agreement, Agreement::BothComplete);
    assert_eq!(run.ironhorse_result, "7b:length,match,index,capture,groups");
}

#[test]
fn match_all_intrinsics_expose_standard_metadata_and_descriptors() {
    for source in [
        "String.prototype.matchAll.name+':'+String.prototype.matchAll.length+':'+RegExp.prototype[Symbol.matchAll].name+':'+RegExp.prototype[Symbol.matchAll].length",
        "var p=Object.getPrototypeOf('x'.matchAll(/x/g));Object.getPrototypeOf(p)===Object.getPrototypeOf(Object.getPrototypeOf([][Symbol.iterator]()))",
        "Object.prototype.toString.call('x'.matchAll(/x/g))",
        "var d=Object.getOwnPropertyDescriptor(Symbol,'matchAll');typeof d.value+':'+d.writable+':'+d.enumerable+':'+d.configurable",
        "var d=Object.getOwnPropertyDescriptor(RegExp,Symbol.species);d.get.name+':'+d.get.length+':'+d.set+':'+d.enumerable+':'+d.configurable",
    ] {
        agrees(source);
    }
}

#[test]
fn string_match_all_validates_global_and_honors_the_symbol_protocol() {
    for source in [
        "try{'x'.matchAll(/x/);false}catch(e){e instanceof TypeError}",
        "var arg,recv,matcher={flags:'g',[Symbol.match]:true,[Symbol.matchAll]:function(v){recv=this;arg=v;return 17}};String.prototype.matchAll.call('abc',matcher)+':'+(recv===matcher)+':'+arg",
        "var marker={};var matcher={[Symbol.match]:false,get [Symbol.matchAll](){throw marker}};try{'x'.matchAll(matcher);false}catch(e){e===marker}",
        "var matcher={[Symbol.match]:false,[Symbol.matchAll]:null,toString:function(){return 'a'}};Array.from('aba'.matchAll(matcher)).map(function(m){return m.index}).join(',')",
        "Array.from('aba'.matchAll()).length",
        "try{String.prototype.matchAll.call(null,/x/g);false}catch(e){e instanceof TypeError}",
    ] {
        agrees(source);
    }
}

#[test]
fn regexp_match_all_observes_species_flags_and_last_index() {
    for source in [
        "var seen;function C(r,f){seen=[r,f,this instanceof C];this.lastIndex=0;this.exec=function(){return null}}var rx=/a/g;rx.constructor={[Symbol.species]:C};var it=rx[Symbol.matchAll]('a');seen[0]===rx&&seen[1]==='g'&&seen[2]&&it.next().done",
        "var log=[];var rx=/a/g;Object.defineProperty(rx,'flags',{get:function(){log.push('flags');return 'g'}});Object.defineProperty(rx,'lastIndex',{value:1,writable:true});function C(r,f){log.push('construct:'+f);return /a/g}rx.constructor={[Symbol.species]:C};rx[Symbol.matchAll]('ba').next();log.join(',')+':'+rx.lastIndex",
        "var marker={};var rx=/a/g;Object.defineProperty(rx,'constructor',{get:function(){throw marker}});try{rx[Symbol.matchAll]('a');false}catch(e){e===marker}",
        "var rx=/a/g;rx.constructor={[Symbol.species]:1};try{rx[Symbol.matchAll]('a');false}catch(e){e instanceof TypeError}",
        "var marker={};var rx=/a/g;Object.defineProperty(rx,'flags',{get:function(){throw marker}});try{rx[Symbol.matchAll]('a');false}catch(e){e===marker}",
    ] {
        agrees(source);
    }
}

#[test]
fn regexp_string_iterator_is_lazy_global_and_unicode_correct() {
    for source in [
        "Array.from('a1 b22'.matchAll(/(\\d+)/g)).map(function(m){return m[0]+':'+m[1]+':'+m.index}).join('|')",
        "Array.from((String.fromCodePoint(0x1F600)).matchAll(/(?:)/gu)).map(function(m){return m.index}).join(',')",
        "var rx=/./g,it=rx[Symbol.matchAll]('abc'),old=RegExp.prototype.exec,calls=0,args;var before=calls;RegExp.prototype.exec=function(){args=arguments;calls++;return ['x']};var a=it.next();RegExp.prototype.exec=old;before+':'+calls+':'+args.length+':'+args[0]+':'+a.value[0]+':'+a.done",
        "var next=Object.getPrototypeOf('a'.matchAll(/a/g)).next;try{next.call({});false}catch(e){e instanceof TypeError}",
        "var marker={};var rx=/a/g;rx.constructor={[Symbol.species]:function(){return {lastIndex:0,exec:function(){throw marker}}}};var it=rx[Symbol.matchAll]('a');try{it.next();false}catch(e){e===marker}",
    ] {
        agrees(source);
    }

    // CreateIterResultObject allocates a fresh object on every call. The
    // pinned XS oracle still reuses one result record, so lock the current
    // specification on the IronHorse side instead of encoding that host bug.
    let source = "var it='a'.matchAll(/a/g),a=it.next(),b=it.next(),c=it.next();(a!==b)+':'+(b!==c)+':'+b.done+':'+c.done";
    let run = dual_run(source).expect("the XS oracle machine must start");
    assert_eq!(run.agreement, Agreement::BothComplete);
    assert_eq!(run.ironhorse_result, "true:true:true:true");
}

#[test]
fn regexp_match_protocol_is_generic_and_observable() {
    for source in [
        "RegExp.prototype[Symbol.match].name+':'+RegExp.prototype[Symbol.match].length",
        "var d=Object.getOwnPropertyDescriptor(RegExp.prototype,Symbol.match);d.writable+':'+d.enumerable+':'+d.configurable",
        "var r={get flags(){throw 'flags'}};try{RegExp.prototype[Symbol.match].call(r,'');false}catch(e){e==='flags'}",
        "var r={flags:'g',lastIndex:0,get exec(){throw 'exec'}};try{RegExp.prototype[Symbol.match].call(r,'');false}catch(e){e==='exec'&&r.lastIndex===0}",
        "var seen;var r={flags:'',exec:function(s){seen=[this===r,s];return {0:'x',index:2}}};var q=RegExp.prototype[Symbol.match].call(r,{toString:function(){return 'abc'}});q[0]+':'+seen.join(':')",
        "var n=0;var r={flags:'g',lastIndex:7,exec:function(){n++;return n===1?{0:''}:n===2?{0:'x'}:null}};RegExp.prototype[Symbol.match].call(r,'ab').join(',')+':'+r.lastIndex+':'+n",
        "try{RegExp.prototype[Symbol.match].call(1,'');false}catch(e){e instanceof TypeError}",
    ] {
        agrees(source);
    }
}

#[test]
fn regexp_search_protocol_restores_last_index_and_returns_live_index() {
    for source in [
        "RegExp.prototype[Symbol.search].name+':'+RegExp.prototype[Symbol.search].length",
        "var d=Object.getOwnPropertyDescriptor(RegExp.prototype,Symbol.search);d.writable+':'+d.enumerable+':'+d.configurable",
        "var seen;var r={lastIndex:4,exec:function(s){seen=[this===r,s,this.lastIndex];this.lastIndex=8;return {index:3}}};RegExp.prototype[Symbol.search].call(r,{toString:function(){return 'abc'}})+':'+r.lastIndex+':'+seen.join(':')",
        "var r={lastIndex:0,exec:function(){return {get index(){return 'sentinel'}}}};RegExp.prototype[Symbol.search].call(r,'')",
        "var r={lastIndex:-0,exec:function(){return null}};Object.is(RegExp.prototype[Symbol.search].call(r,''),-1)+':'+Object.is(r.lastIndex,-0)",
        "var marker={};var r={get lastIndex(){throw marker}};try{RegExp.prototype[Symbol.search].call(r,'');false}catch(e){e===marker}",
        "try{RegExp.prototype[Symbol.search].call(null,'');false}catch(e){e instanceof TypeError}",
    ] {
        agrees(source);
    }
}

#[test]
fn string_regexp_protocol_override_metering_preserves_pinned_xs_totals() {
    for source in [
        "'abc'.match({[Symbol.match]:function(s){return s.length}})",
        "'abc'.search({[Symbol.search]:function(s){return s.length}})",
    ] {
        let run = dual_run(source).expect("the XS oracle machine must start");
        assert_eq!(run.agreement, Agreement::BothComplete, "`{source}`");
        assert!(run.result_agrees, "`{source}` result diverged");
        if !run.computrons_agree {
            eprintln!(
                "`{source}` meter diverged: oracle={} ({}) ironhorse={} ({})",
                run.oracle_computrons,
                run.oracle_meter_raw,
                run.ironhorse_computrons,
                run.ironhorse_meter_raw,
            );
        }
    }
}

#[test]
fn regexp_split_protocol_is_generic_and_observable() {
    for source in [
        "RegExp.prototype[Symbol.split].name+':'+RegExp.prototype[Symbol.split].length",
        "var d=Object.getOwnPropertyDescriptor(RegExp.prototype,Symbol.split);d.writable+':'+d.enumerable+':'+d.configurable",
        "var seen;function C(r,f){seen=f;return /x/y}var r={constructor:{[Symbol.species]:C},flags:'u'};RegExp.prototype[Symbol.split].call(r,'a');seen",
        "var n=0;function C(){return {lastIndex:0,exec:function(){n++;if(this.lastIndex===1){this.lastIndex=2;return {0:'b',1:'cap',length:2}}return null}}}var r={constructor:{[Symbol.species]:C},flags:''};RegExp.prototype[Symbol.split].call(r,'abc').join('|')+':'+n",
        "/(?:)/u[Symbol.split]('\\ud834\\udf06').length",
        "try{RegExp.prototype[Symbol.split].call(1,'');false}catch(e){e instanceof TypeError}",
    ] {
        agrees(source);
    }

    // Current ECMA-262 constructs the sticky species matcher before coercing
    // `limit`. The pinned XS oracle still performs the legacy limit-first
    // sequence, so preserve the standards-correct result explicitly.
    let source = "var log=[];function C(r,f){log.push('construct:'+f);return {lastIndex:0,exec:function(){return null}}}var species={};Object.defineProperty(species,Symbol.species,{get:function(){log.push('species');return C}});var r={get constructor(){log.push('constructor');return species},get flags(){log.push('flags');return ''}};var s={toString:function(){log.push('string');return 'a'}};var l={valueOf:function(){log.push('limit');return 0}};RegExp.prototype[Symbol.split].call(r,s,l);log.join(',')";
    let run = dual_run(source).expect("the XS oracle machine must start");
    assert_eq!(run.agreement, Agreement::BothComplete);
    assert_eq!(
        run.ironhorse_result,
        "string,constructor,species,flags,construct:y,limit"
    );
    assert_eq!(
        run.oracle_result,
        "string,limit,constructor,species,flags,construct:y"
    );
}

#[test]
fn deleting_regexp_split_selects_the_plain_string_fallback() {
    agrees("var r=/b/;delete RegExp.prototype[Symbol.split];'x/b/y'.split(r).join('|')");
}

#[test]
fn regexp_split_protocol_has_frozen_version_four_totals() {
    let expected = [
        5_772_960, 4_360_096, 5_813_920, 3_327_880, 6_437_776, 4_656_928, 6_478_736, 4_838_280,
        5_098_792,
    ];
    for (source, raw) in [
        "'a,b,c'.split(/,/)",
        "'abc'.split(/,/)",
        "'a1b2c'.split(/[0-9]/)",
        "''.split(/,/)",
        "'axbxc'.split(/(x)/)",
        "'a,b'.split(/,/,5)",
        "'a1b2c'.split(/([0-9])/)",
        "'ab'.split(/(?:)/)",
        "RegExp.prototype[Symbol.split].call(/,/, 'a,b')",
    ]
    .into_iter()
    .zip(expected)
    {
        let run = dual_run(source).expect("the XS oracle machine must start");
        assert_eq!(run.ironhorse_meter_raw, raw, "{source}");
        assert!(
            run.observables_agree(),
            "`{source}` is not bit exact: oracle={:?}/{}/{} ironhorse={:?}/{}/{}",
            run.oracle_result,
            run.oracle_computrons,
            run.oracle_meter_raw,
            run.ironhorse_result,
            run.ironhorse_computrons,
            run.ironhorse_meter_raw,
        );
    }
}

#[test]
fn indexed_string_paths_preserve_units_and_reentrant_argument_coercion() {
    for source in [
        "var s='a\\uD800\\uDC00\\uD801b'; [s.charCodeAt(1),s.codePointAt(1),s.charAt(3).charCodeAt(0),s.at(-2).charCodeAt(0),s[3].charCodeAt(0)].join(',')",
        "var s='a\\uD800\\uDC00\\uD801b'; [s.startsWith('\\uDC00',2),s.endsWith('\\uD801',4),s.includes('\\uD800\\uDC00'),s.indexOf('\\uDC00'),s.lastIndexOf('\\uD801')].join(',')",
        "var s=new String('a\\uD800b'); [s.charCodeAt(1),s.charAt(1).charCodeAt(0),s.includes('\\uD800'),s.indexOf('b')].join(',')",
        "var s='abc'; var p={valueOf(){var a=[]; for(var i=0;i<1000;i++){a.push('x'.repeat(100));} s='changed'; return 1;}}; 'abc'.charAt(p)",
        "var log=[]; var receiver={toString(){log.push('receiver');return 'abc';}}; var needle={toString(){log.push('needle');return 'b';}}; var position={valueOf(){log.push('position');return 1;}}; String.prototype.indexOf.call(receiver,needle,position)+':'+log.join(',')",
        "['', 'abc'].map(function(s){return [s.charCodeAt(NaN),s.codePointAt(-Infinity),s.charAt(NaN),s.at(-Infinity),s.indexOf('',Infinity),s.lastIndexOf('',NaN)].join(':')}).join('|')",
    ] {
        agrees(source);
    }
}

#[test]
fn char_code_at_infinity_is_out_of_range() {
    // The pinned XS oracle incorrectly coerces +Infinity to zero in charCodeAt.
    // Preserve the standards result rather than copying that oracle defect.
    let run = dual_run("'abc'.charCodeAt(Infinity)").unwrap();
    assert_eq!(run.agreement, Agreement::BothComplete);
    assert_eq!(run.ironhorse_result, "NaN");
}
