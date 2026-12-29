use super::*;
use crate::parser::parse;
use crate::stuki::outline::outline;

fn outline_of(spec: &str) -> String {
    let spec = parse(spec).unwrap_or_else(|e| panic!("{}", e[0].title));
    outline(&from_spec(&spec, "T").program)
}

#[test]
fn count() {
    let out = outline_of(
        "Be:\nn∈N,\nszamok∈N[1..n]\nKi:\ndb∈N\nEf:\n-\nUf:\ndb=DARAB(i=1..n, szamok[i] mod 2 = 1)\n",
    );
    assert_eq!(
        out,
        "== T\nvars i:Egész\nBe: n, szamok\ndb:=0\n[while i=1..n]\n  [if szamok[i] mod 2 = 1]\n    db:=db+1\nKi: db\n"
    );
}

#[test]
fn sum_with_condition_and_english_words() {
    let out = outline_of(
        "In:\nn∈N,\nx∈R[1..n]\nOut:\ns∈R\nPre:\n-\nPost:\ns=SUM(i=1..n, x[i], x[i]>0)\n",
    );
    assert_eq!(
        out,
        "== T\nvars i:Integer\nIn: n, x\ns:=0\n[while i=1..n]\n  [if x[i]>0]\n    s:=s+x[i]\nOut: s\n"
    );
}

#[test]
fn max_and_search() {
    let out = outline_of(
        "Be:\nn∈N,\nx∈Z[1..n]\nKi:\nmi∈N,\nme∈Z,\nvan∈L,\nind∈N\nEf:\nn>0\nUf:\n(mi,me)=MAX(i=1..n, x[i]) és (van,ind)=KERES(j=1..n, x[j]<0)\n",
    );
    assert_eq!(
        out,
        "== T\nvars i, j:Egész\nBe: n, x\n\
         mi:=1\nme:=x[1]\n[while i=2..n]\n  [if x[i]>me]\n    mi:=i\n    me:=x[i]\n\
         j:=1\n[while j≤n és nem (x[j]<0)]\n  j:=j+1\nvan:=j≤n\n[if van]\n  ind:=j\nKi: mi, me, van, ind\n"
    );
}

#[test]
fn empty_slot_gets_a_local_and_order_follows_dependencies() {
    let out = outline_of(
        "Be:\nn∈N,\nx∈Z[1..n]\nKi:\nme∈Z,\nk∈Z\nEf:\nn>0\nUf:\nk=me*2 és (,me)=MAX(i=1..n, x[i])\n",
    );
    assert!(
        out.starts_with("== T\nvars maxind, i:Egész\nBe: n, x\nmaxind:=1\nme:=x[1]\n"),
        "{out}"
    );
    assert!(out.ends_with("k:=me*2\nKi: me, k\n"), "{out}");
}

#[test]
fn nested_pattern_and_elementwise_loop() {
    let out = outline_of(
        "Be:\nn∈N,\nm∈N,\nt∈Z[1..n,1..m]\nKi:\ny∈N[1..n]\nEf:\n-\nUf:\n∀i∈[1..n]:(y[i]=DARAB(j=1..m, t[i,j]>0))\n",
    );
    assert_eq!(
        out,
        "== T\nvars i, db, j:Egész\nBe: n, m, t\n[while i=1..n]\n  db:=0\n  [while j=1..m]\n    [if t[i,j]>0]\n      db:=db+1\n  y[i]:=db\nKi: y\n"
    );
}

#[test]
fn functions_get_their_own_structogram() {
    let out = outline_of(
        "Be:\nn∈N,\nx∈Z[1..n]\nKi:\nvan∈L\nFv:\njo:N->L, jo(i)=x[i]>0 és x[i] mod 2=0\nEf:\n-\nUf:\nvan=∃i∈[1..n]:(jo(i))\n",
    );
    assert_eq!(
        out,
        "== T\nvars i:Egész\nBe: n, x\ni:=1\n[while i≤n és nem jo(i)]\n  i:=i+1\nvan:=i≤n\nKi: van\n\
         == jo(i:Egész):Logikai\n-\nreturn x[i]>0 és x[i] mod 2=0\n"
    );
}

#[test]
fn condmax_and_a_condition_on_the_result() {
    let spec = parse(
        "Be:\nn∈N,\nx∈Z[1..n]\nKi:\nvan∈L,\nmi∈N,\nme∈Z\nEf:\n-\nUf:\n(van,mi,me)=MAXHA(i=1..n, x[i], x[i]<0) és me<0\n",
    )
    .unwrap();
    let g = from_spec(&spec, "");
    assert!(g.unset.is_empty());
    let out = outline(&g.program);
    assert_eq!(
        out,
        "== Főprogram\nvars i:Egész\nBe: n, x\nvan:=hamis\n[while i=1..n]\n\
         [case nem (x[i]<0)]\n    -\n\
         [case x[i]<0 és van]\n    [if x[i]>me]\n      mi:=i\n      me:=x[i]\n\
         [case x[i]<0 és nem van]\n    van:=igaz\n    mi:=i\n    me:=x[i]\n\
         Ki: van, mi, me\n"
            .replace("[case", "  [case")
    );
}

#[test]
fn implications_become_one_decision() {
    let out = outline_of(
        "Be:\nn∈N,\nar∈N[1..n],\nk∈N\nSa:\nvan∈L,\nind∈N\nKi:\nsorszam∈Z\nEf:\n-\nUf:\n\
         (van -> sorszam=ind) és (nem van -> sorszam=-1) és\n(van,ind)=KERES(i=1..n, ar[i]<k) és k=k\n",
    );
    assert_eq!(
        out,
        "== T\nvars i:Egész\nBe: n, ar, k\ni:=1\n[while i≤n és nem (ar[i]<k)]\n  i:=i+1\nvan:=i≤n\n\
         [if van]\n  ind:=i\n  sorszam:=ind\n[else]\n  sorszam:=-1\nKi: sorszam\n"
    );
    // a search inside the condition comes first; the rest of the condition decides
    let out = outline_of(
        "In:\nn∈N,\nx∈N[1..n]\nAux:\nvan∈L,\nind∈N\nOut:\nlib∈N\nPre:\n-\nPost:\n\
         (van,ind)=SEARCH(i=1..n-1, x[i]<x[i+1]) and\n      van -> lib=x[ind]\n",
    );
    assert!(
        out.ends_with("[if van]\n  ind:=i\n  lib:=x[ind]\nOut: lib\n"),
        "{out}"
    );
}

#[test]
fn names_are_unique_per_structogram() {
    let out = outline_of(
        "In:\nn∈N,\nm∈N,\nt∈N[1..n,1..m]\nOut:\nmx∈N\nFn:\nmc:N->N x N, mc(i)=MAX(j=1..m, t[i,j])\nPre:\n-\nPost:\n(mx,)=MAX(i=1..n, mc(i).maxval)\n",
    );
    assert!(
        out.contains("== mc(i:Integer):Integer x Integer\nvars maxind, maxval, j:Integer"),
        "{out}"
    );
    assert!(out.contains("maxval:=mc(1).maxval\n"), "{out}");
}

#[test]
fn sum_in_a_function() {
    let out = outline_of(
        "Be:\nn∈N,\nx∈R[1..n]\nKi:\natl∈R\nFv:\nossz:N->R, ossz(k)=SZUMMA(i=1..k, x[i])\nEf:\nn>0\nUf:\natl=ossz(n)/n\n",
    );
    assert_eq!(
        out,
        "== T\nBe: n, x\natl:=ossz(n)/n\nKi: atl\n\
         == ossz(k:Egész):Valós\nvars s:Valós, i:Egész\ns:=0\n[while i=1..k]\n  s:=s+x[i]\nreturn s\n"
    );
}

const TABLE: &str = "Be:\nn∈Z,\nm∈Z,\nx∈Z[1..n],\nt∈Z[1..n,1..m]\nKi:\n";
const REST: &str = " és n=n és m=m és x=x és t=t\n";

fn table(tail: &str) -> String {
    outline_of(&format!("{TABLE}{tail}{REST}"))
}

#[test]
fn branches_that_exclude_each_other_are_one_decision() {
    assert_eq!(
        table("s∈Z\nEf:\n-\nUf:\n(n>m -> s=n) és (n≤m -> s=m)"),
        "== T\nBe: n, m, x, t\n[if n>m]\n  s:=n\n[else]\n  s:=m\nKi: s\n"
    );
    assert_eq!(
        table("s∈Z\nEf:\n-\nUf:\n(n<m -> s=n) és (m≤n -> s=m)"),
        "== T\nBe: n, m, x, t\n[if n<m]\n  s:=n\n[else]\n  s:=m\nKi: s\n"
    );
    assert_eq!(
        table("s∈Z\nEf:\n-\nUf:\n(n>0 -> s=1) és (n=0 -> s=0) és (n<0 -> s=-1)"),
        "== T\nBe: n, m, x, t\n[case n>0]\n  s:=1\n[case n=0]\n  s:=0\n[case n<0]\n  s:=-1\nKi: s\n"
    );
}

#[test]
fn a_nested_loop_with_the_same_variable_gets_its_own() {
    assert_eq!(
        table("s∈Z\nEf:\n-\nUf:\ns=SZUMMA(i=1..n, SZUMMA(i=1..m, t[1,i]))"),
        "== T\nvars i, s2, i2:Egész\nBe: n, m, x, t\ns:=0\n[while i=1..n]\n  s2:=0\n  \
         [while i2=1..m]\n    s2:=s2+t[1,i2]\n  s:=s+s2\nKi: s\n"
    );
}

#[test]
fn patterns_inside_a_condition_become_steps() {
    assert_eq!(
        table("van∈L\nEf:\n-\nUf:\nvan=∃i∈[1..n]:(SZUMMA(j=1..m, t[i,j])>0)"),
        "== T\nvars i, s, j:Egész\nBe: n, m, x, t\nvan:=hamis\ni:=1\n\
         [while i≤n és nem van]\n  s:=0\n  [while j=1..m]\n    s:=s+t[i,j]\n  van:=s>0\n  i:=i+1\nKi: van\n"
    );
    let search = table("van∈L,\nk∈N\nEf:\n-\nUf:\n(van,k)=KERES(i=1..n, SZUMMA(j=1..m, t[i,j])>3)");
    assert!(
        search.ends_with("  van:=s>3\n  i:=i+1\n[if van]\n  k:=i-1\nKi: van, k\n"),
        "{search}"
    );
    let all = table("van∈L\nEf:\n-\nUf:\nvan=∀i∈[1..n]:(DARAB(j=1..m, t[i,j]>0)>0)");
    assert!(
        all.contains("van:=igaz\ni:=1\n[while i≤n és van]\n"),
        "{all}"
    );
    let select = table("k∈N\nEf:\n-\nUf:\nk=KIVÁLASZT(i>=1, SZUMMA(j=1..m, t[i,j])>0)");
    assert!(
        select.contains("van:=hamis\ni:=0\n[while nem van]\n  i:=i+1\n  s:=0\n")
            && select.ends_with("  van:=s>0\nk:=i\nKi: k\n"),
        "{select}"
    );
    let condmax = table(
        "van∈L,\nmi∈N,\nme∈Z\nEf:\n-\nUf:\n(van,mi,me)=MAXHA(i=1..n, x[i], DARAB(j=1..m, t[i,j]>0)>2)",
    );
    assert!(
        condmax.contains("  [case nem (db>2)]\n") && condmax.contains("  [case db>2 és van]\n"),
        "{condmax}"
    );
    let decision = table(
        "s∈Z\nEf:\n-\nUf:\n(DARAB(i=1..n, x[i]>0)>1 -> s=1) és (DARAB(i=1..n, x[i]>0)≤1 -> s=0)",
    );
    assert!(
        decision.ends_with("[if db>1]\n  s:=1\n[else]\n  s:=0\nKi: s\n"),
        "{decision}"
    );
    for out in [search, all, select, condmax, decision] {
        assert!(!out.contains("SZUMMA") && !out.contains("DARAB"), "{out}");
    }
}

#[test]
fn the_first_element_of_a_maximum_gets_the_same_steps() {
    assert_eq!(
        table("mi∈N,\nme∈Z\nEf:\nn>0\nUf:\n(mi,me)=MAX(i=1..n, SZUMMA(j=1..m, t[i,j]))"),
        "== T\nvars i, s, j:Egész\nBe: n, m, x, t\n[while i=1..n]\n  s:=0\n  [while j=1..m]\n    \
         s:=s+t[i,j]\n  [if i=1 vagy s>me]\n    mi:=i\n    me:=s\nKi: mi, me\n"
    );
}

#[test]
fn a_part_of_a_pattern_becomes_steps() {
    assert_eq!(
        table("s∈Z\nEf:\nn>0\nUf:\ns=MAX(i=1..n, x[i]).maxval+1"),
        "== T\nvars maxind, maxért, i:Egész\nBe: n, m, x, t\nmaxind:=1\nmaxért:=x[1]\n\
         [while i=2..n]\n  [if x[i]>maxért]\n    maxind:=i\n    maxért:=x[i]\ns:=maxért+1\nKi: s\n"
    );
    // issue #5: the maximum inside the condition of a filter
    let out = outline_of(
        "Be: nDb∈N, tDb∈N, h∈Z[1..tDb,1..nDb]\nKi: db∈N, maxosak∈N[1..db]\nEf: 1<=nDb\n\
         Uf: (db, maxosak)=KIVÁLOGAT(i=1..tDb,∃j∈[1..nDb]:(h[i,j] = MAX(i=1..tDb,h[i,j]).2),i)\n",
    );
    assert!(!out.contains("(!)") && !out.contains("MAX"), "{out}");
}

#[test]
fn elements_and_loops_with_decisions_become_steps() {
    assert_eq!(
        table("y∈Z[1..n]\nEf:\n-\nUf:\ny[1]=x[1] és ∀i∈[2..n]:(y[i]=y[i-1]+x[i])"),
        "== T\nvars i:Egész\nBe: n, m, x, t\ny[1]:=x[1]\n[while i=2..n]\n  y[i]:=y[i-1]+x[i]\nKi: y\n"
    );
    assert_eq!(
        table("y∈Z[1..n]\nEf:\n-\nUf:\n∀i∈[1..n]:((x[i]>0 -> y[i]=1) és (x[i]≤0 -> y[i]=0))"),
        "== T\nvars i:Egész\nBe: n, m, x, t\n[while i=1..n]\n  [if x[i]>0]\n    y[i]:=1\n  [else]\n    y[i]:=0\nKi: y\n"
    );
    // conditions on the result are left out
    assert_eq!(
        table(
            "db∈N,\ny∈Z[1..db]\nEf:\n-\nUf:\n(db,y)=KIVÁLOGAT(i=1..n, x[i]>0, x[i]) és ∀i∈[1..db]:(y[i]>0)"
        ),
        "== T\nvars i:Egész\nBe: n, m, x, t\ndb:=0\n[while i=1..n]\n  [if x[i]>0]\n    db:=db+1\n    y[db]:=x[i]\nKi: db, y\n"
    );
}

#[test]
fn the_else_branch_may_set_what_the_pattern_set() {
    // issue #9
    let out = outline_of(
        "Be:\nn∈N, x∈Z[1..n]\nSa:\nvan∈L\nKi:\nm∈Z\nEf:\n-\nUf:\n\
         van -> (van, , m)=FELTMAX(i=1..n, x[i], x[i]>0) és\nnem van -> m = 0\n",
    );
    assert!(
        out.ends_with("[if van]\n  -\n[else]\n  m:=0\nKi: m\n"),
        "{out}"
    );
}

#[test]
fn a_pattern_that_cannot_become_steps_leaves_its_output_unset() {
    let spec = parse(&format!(
        "{TABLE}s∈Z\nEf:\nn>0\nUf:\ns=MAX(i=1..n, x[i]).3{REST}"
    ))
    .unwrap();
    let g = from_spec(&spec, "T");
    assert_eq!(g.unset, ["s"]);
    assert_eq!(outline(&g.program), "== T\nBe: n, m, x, t\nKi: s\n");
}

#[test]
fn general_sum_with_an_operator() {
    let spec = |ki: &str, uf: &str| {
        outline_of(&format!(
            "Be:\nn∈N,\nt∈Z[1..n]\nKi:\n{ki}\nEf:\n-\nUf:\n{uf}\n"
        ))
    };
    assert_eq!(
        spec("s∈Z", "s=SZUMMA(i=1..n, t[i], 0, +)"),
        "== T\nvars i:Egész\nBe: n, t\ns:=0\n[while i=1..n]\n  s:=s+t[i]\nKi: s\n"
    );
    assert_eq!(
        spec("p∈Z", "p=SZUMMA(i=1..n, t[i], 1, *)"),
        "== T\nvars i:Egész\nBe: n, t\np:=1\n[while i=1..n]\n  p:=p*t[i]\nKi: p\n"
    );
    // a condition as the value needs brackets next to a word operator; the word follows the language
    assert_eq!(
        spec("s∈L", "s=SZUMMA(i=1..n, t[i]>0, igaz, és)"),
        "== T\nvars i:Egész\nBe: n, t\ns:=igaz\n[while i=1..n]\n  s:=s és (t[i]>0)\nKi: s\n"
    );
    assert_eq!(
        outline_of("In: n∈N, t∈Z[1..n]\nOut: s∈L\nPre: -\nPost: s=SUM(i=1..n, t[i]>0, false, or)"),
        "== T\nvars i:Integer\nIn: n, t\ns:=false\n[while i=1..n]\n  s:=s or (t[i]>0)\nOut: s\n"
    );
    // the start value is not 0 and not a condition
    assert_eq!(
        spec("s∈Z", "s=SZUMMA(i=1..n, t[i], 10, +)"),
        "== T\nvars i:Egész\nBe: n, t\ns:=10\n[while i=1..n]\n  s:=s+t[i]\nKi: s\n"
    );
}

#[test]
fn general_sum_with_a_function() {
    let out = outline_of(
        "Be:\nn∈N,\nt∈Z[1..n]\nKi:\ns∈Z\nFv:\nadd:Z x Z->Z,\nadd(a,b)=2*a+b\nEf:\n-\nUf:\ns=SZUMMA(i=1..n, t[i], 0, add)\n",
    );
    assert!(
        out.contains("s:=0\n[while i=1..n]\n  s:=add(s, t[i])\nKi: s"),
        "{out}"
    );
    // the function gets its own structogram, like every Fv
    assert!(out.contains("== add"), "{out}");
}

#[test]
fn general_sum_needs_an_operation() {
    let err = |uf: &str| {
        let src =
            format!("Be:\nn∈N,\nt∈Z[1..n]\nKi:\ns∈Z\nFv:\nf:Z->Z,\nf(a)=a\nEf:\n-\nUf:\n{uf}\n");
        parse(&src)
            .err()
            .map(|e| e[0].title.clone())
            .unwrap_or_default()
    };
    assert!(err("s=SZUMMA(i=1..n, t[i], 0, 5)").contains("operator"));
    assert!(err("s=SZUMMA(i=1..n, t[i], 0, nincs)").contains("nincs"));
    // a function with one parameter can't combine two values
    assert!(err("s=SZUMMA(i=1..n, t[i], 0, f)").contains('f'));
}

#[test]
fn a_pattern_written_twice_is_computed_once() {
    let out = outline_of(
        "Be: n∈N, pontok∈Z[1..n]\nKi: db∈N\nFv: elsoUres:Z[]->N,\nelsoUres(t)={KERES(j=1..n,t[j]=0).2, ha KERES(j=1..n,t[j]=0).1; n egyébként}\nEf: -\nUf: db=elsoUres(pontok)\n",
    );
    assert!(
        out.ends_with(
            "vars ret, ind, j:Egész, van:Logikai\nj:=1\n[while j≤n és nem (t[j]=0)]\n  j:=j+1\nvan:=j≤n\n[if van]\n  ind:=j\n  ret:=ind\n[else]\n  ret:=n\nreturn ret\n"
        ),
        "{out}"
    );
}

const NICE_WIND: &str = "In: n∈Z, k∈N, szel∈N[1..n]\nAux: found∈L\nOut: nap∈Z\nFn: nicewind: N->L, nicewind(x) = FORALL(i=1..k, 10≤szel[i+x-1]≤100)\nPre: 1≤n≤1000 and 1≤k≤10 and ∀i∈[1..n]:(0≤szel[i]≤200)\nPost: (found, nap) = SEARCH(i=1..n-(k-1), nicewind(i)) and not(found) -> nap = -1\n";

/// `… and not found -> nap=-1`: the implication gives `nap` a value again, as one decision.
#[test]
fn an_implication_may_reassign_what_the_condition_computed() {
    let expected = "== T\nvars i:Integer\nIn: n, k, szel\ni:=1\n[while i≤n-(k-1) and not nicewind(i)]\n  i:=i+1\n\
         found:=i≤n-(k-1)\n[if found]\n  nap:=i\n[else]\n  nap:=-1\nOut: nap\n";
    let out = outline_of(NICE_WIND);
    assert!(out.starts_with(expected), "{out}");
    // the same with the implication as a part of its own
    let own = NICE_WIND.replace("and not(found) -> nap = -1", "and (not(found) -> nap = -1)");
    let out = outline_of(&own);
    assert!(out.starts_with(expected), "{out}");
}

#[test]
fn a_function_returning_a_search_starts_the_index_at_zero() {
    // `ind` is only set when something is found, and the function returns it either way
    let spec = parse(
        "Be:\nn∈N,\nx∈N[1..n]\nKi:\nok∈L\nFn:\nfirst:N->L x N,\nfirst(i)=KERES(j=i+1..n, x[j]=x[i])\nEf:\n-\nUf:\nok=first(1).1\n",
    )
    .unwrap_or_else(|e| panic!("{}", e[0].title));
    let out = outline(&from_spec(&spec, "T").program);
    let f = out.split("== first").nth(1).unwrap_or_default();
    assert!(
        f.contains("\nind:=0\n") && f.contains("\nvan:=j≤n"),
        "{out}"
    );
    // and it runs: the tuple has a value on every path
    let program = from_spec(&spec, "T").program;
    let runner = crate::stuki::run::Runner::new(&program, &spec).unwrap();
    let t = "n: 3\nx: [1, 2, 3]\nok: false\n";
    let v = runner.test(t, &std::sync::atomic::AtomicBool::new(false));
    assert!(v.pass, "{}", v.message);
}

#[test]
fn cases_become_a_multi_way_decision() {
    let out =
        outline_of("In:\nx∈Z\nOut:\ns∈Z\nPre:\n-\nPost:\ns={1, if x>0; 2, if x<0; 0 otherwise}\n");
    assert_eq!(
        out,
        "== T\nIn: x\n[case x>0]\n  s:=1\n[case x<0]\n  s:=2\n[case else]\n  s:=0\nOut: s\n"
    );
    // Hungarian words, and no `egyébként`: no default case
    let out = outline_of("Be:\nx∈Z\nKi:\ns∈Z\nEf:\n-\nUf:\ns={x, ha x>0; -x, ha x<0}\n");
    assert_eq!(
        out,
        "== T\nBe: x\n[case x>0]\n  s:=x\n[case x<0]\n  s:=-x\nKi: s\n"
    );
}

#[test]
fn one_case_and_an_otherwise_is_an_if() {
    let out = outline_of("Be:\nx∈Z\nKi:\ns∈Z\nEf:\n-\nUf:\ns={x, ha x>0; 0 egyébként}\n");
    assert_eq!(
        out,
        "== T\nBe: x\n[if x>0]\n  s:=x\n[else]\n  s:=0\nKi: s\n"
    );
}

#[test]
fn cases_assigned_to_an_element_and_with_a_pattern_in_a_branch() {
    let out = outline_of(
        "Be:\nn∈N,\nx∈Z[1..n]\nKi:\ny∈Z[1..n]\nEf:\n-\nUf:\n∀i∈[1..n]:(y[i]={1, ha x[i]>0; 0 egyébként})\n",
    );
    assert!(
        out.contains("[if x[i]>0]\n    y[i]:=1\n  [else]\n    y[i]:=0\n"),
        "{out}"
    );
    let out = outline_of(
        "Be:\nn∈N,\nx∈Z[1..n]\nKi:\ns∈Z\nEf:\n-\nUf:\ns={SUM(i=1..n, x[i]), ha x[1]>0; 0 egyébként}\n",
    );
    assert!(
        out.ends_with(
            "[if x[1]>0]\n  s2:=0\n  [while i=1..n]\n    s2:=s2+x[i]\n  s:=s2\n[else]\n  s:=0\nKi: s\n"
        ),
        "{out}"
    );
    assert!(!out.contains("SUM"), "{out}");
}

#[test]
fn a_function_defined_by_cases_is_a_decision_that_sets_the_result() {
    let out = outline_of(
        "// title: adev\nIn: n∈N, arr∈C[1..n]\nOut: adev∈S\nFv: set: Z x Z -> S, set(adam, eva) = {\n  \"EVA\", if eva > adam;\n  \"ADAM\", if adam > eva;\n  \"DONTETLEN\" otherwise\n}\nPre: n ≥ 1\nPost: adev = set(COUNT(i=1..n, arr[i] = 'A'), COUNT(i=1..n, arr[i] = 'E'))\n",
    );
    assert!(
        out.contains(
            "== set(adam:Integer, eva:Integer):String\nvars ret:String\n[case eva > adam]\n  ret:=\"EVA\"\n[case adam > eva]\n  ret:=\"ADAM\"\n[case else]\n  ret:=\"DONTETLEN\"\nreturn ret\n"
        ),
        "{out}"
    );
}

#[test]
fn a_sorted_permutation_is_a_copy_and_an_insertion_sort() {
    let out = outline_of(
        "Be:\nn∈N,\nx∈Z[1..n]\nSa:\nr∈Z[1..n]\nKi:\nsz∈N\nFv:\ndb:Z[] x Z->N,\ndb(t,e)=DARAB(j=1..n, t[j]=e)\nEf:\n-\nUf:\n\
         FORALL(i=1..n, db(r,x[i])=db(x,x[i])) és\nFORALL(i=1..n-1, r[i]<=r[i+1]) és\nsz=r[1]\n",
    );
    assert!(
        out.contains(
            "[while i=1..n]\n  r[i]:=x[i]\n[while i=2..n]\n  j2:=i-1\n  [while j2≥1 és nem (r[j2]<=r[j2+1])]\n    seged:=r[j2]\n    r[j2]:=r[j2+1]\n    r[j2+1]:=seged\n    j2:=j2-1\n"
        ),
        "{out}"
    );
    // the sorted array may be read afterwards
    assert!(out.contains("sz:=r[1]"), "{out}");
}

#[test]
fn an_array_without_a_matching_input_is_not_sorted() {
    // `r` is only said to be in order: there is nothing to copy it from
    let spec = parse(
        "Be:\nn∈N\nSa:\nr∈Z[1..n]\nKi:\nsz∈N\nEf:\n-\nUf:\nFORALL(i=1..n-1, r[i]<=r[i+1]) és sz=n és r[1]=r[1]\n",
    )
    .unwrap_or_else(|e| panic!("{}", e[0].title));
    let out = outline(&from_spec(&spec, "T").program);
    assert!(!out.contains("seged"), "{out}");
}

#[test]
fn fields_of_array_elements_are_set_in_a_loop() {
    let out = outline_of(
        "Be:\nn∈N,\nx∈N[1..n]\nKi:\no∈Par[1..2],\nPar=(a:N x b:N)\nEf:\n-\nUf:\n\
         FORALL(k=1..2, o[k].a=k és o[k].b=k*2) és x[1]=x[1] és n=n\n",
    );
    assert!(
        out.contains("[while k=1..2]\n  o[k].a:=k\n  o[k].b:=k*2\n"),
        "{out}"
    );
}

#[test]
fn writes_to_one_array_keep_their_written_order() {
    let out = outline_of(
        "Be:\nn∈N,\nx∈N[1..n]\nKi:\ny∈N[1..n+1]\nEf:\nn>=1\nUf:\ny[1]=0 és ∀i∈[1..n]:(y[i+1]=y[i]+x[i])\n",
    );
    let first = out.find("y[1]:=0").unwrap_or(usize::MAX);
    let then = out.find("y[i+1]:=y[i]+x[i]").unwrap_or(0);
    assert!(first < then, "{out}");
}
