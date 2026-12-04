//! The C# program that is made from a specification becomes structograms that pass the
//! specification's test case when they run: spec → From spec → C# → To Stuki → Run tests.
//! Every way of writing the program is tried: test values or console input, with and without
//! the friendly (not redirected) version, with and without the methods of the parts.

use std::sync::atomic::AtomicBool;

use speci_local::csharp::{Inputs, convert_opts};
use speci_local::ioplan::IoLayout;
use speci_local::parse;
use speci_local::stuki::from_csharp::{Context, from_csharp_with};
use speci_local::stuki::from_spec::from_spec;
use speci_local::stuki::model::Program;
use speci_local::stuki::run::Runner;

const HATAR: &str = "Be:\nn∈N,\nutasok∈N[1..(2*n)]\nKi:\ngyogyo∈N\nAux:\nind∈N,\nvan∈L\nFn:\ntav:N->L x N,\ntav(i) = KERES(j=i+1..(2*n), utasok[j] = utasok[i])\nEf:\nn≥1\nUf:\n(van, ind, ) = FELTMIN(i=1..((2*n)-1), tav(i).2 - i, tav(i).1) and\nvan -> gyogyo = utasok[ind]\n";

const CASES: &[(&str, &str, &str)] = &[
    (
        "border station: a function with a tuple result",
        HATAR,
        "n: 4\nutasok: [1,2,3,4,1,2,3,4]\ngyogyo: 1\nind: 1\nvan: true\n",
    ),
    (
        "border station: the first pair is not the earliest",
        HATAR,
        "n: 3\nutasok: [1,3,1,3,2,2]\ngyogyo: 2\nind: 5\nvan: true\n",
    ),
    (
        "count (Hungarian)",
        "Be:\nn∈N,\nszamok∈N[1..n]\nKi:\ndb∈N\nEf:\n-\nUf:\ndb=DARAB(i=1..n, szamok[i] mod 2 = 1)\n",
        "n: 5\nszamok: [3, 72, 81, 4, 5]\ndb: 3\n",
    ),
    (
        "sum with a condition (English)",
        "In:\nn∈N,\nx∈R[1..n]\nOut:\ns∈R\nPre:\n-\nPost:\ns=SUM(i=1..n, x[i], x[i]>0)\n",
        "n: 4\nx: [1.5, -2, 3, 0.5]\ns: 5\n",
    ),
    (
        "maximum and search",
        "Be:\nn∈N,\nx∈Z[1..n]\nKi:\nmi∈N,\nme∈Z,\nvan∈L,\nind∈N\nEf:\nn>0\nUf:\n(mi,me)=MAX(i=1..n, x[i]) és (van,ind)=KERES(j=1..n, x[j]<0)\n",
        "n: 4\nx: [3, 9, -2, 5]\nmi: 2\nme: 9\nvan: true\nind: 3\n",
    ),
    (
        "count in every row of a matrix",
        "Be:\nn∈N,\nm∈N,\nt∈Z[1..n,1..m]\nKi:\ny∈N[1..n]\nEf:\n-\nUf:\n∀i∈[1..n]:(y[i]=DARAB(j=1..m, t[i,j]>0))\n",
        "n: 2\nm: 3\nt: [[1, -1, 2], [0, 0, 5]]\ny: [2, 1]\n",
    ),
    (
        "a function of the specification",
        "Be:\nn∈N,\nx∈Z[1..n]\nKi:\nvan∈L\nFv:\njo:N->L, jo(i)=x[i]>0 és x[i] mod 2=0\nEf:\n-\nUf:\nvan=∃i∈[1..n]:(jo(i))\n",
        "n: 3\nx: [1, -4, 6]\nvan: true\n",
    ),
    (
        "a function defined by cases that use a search",
        "Be: n∈N, pontok∈Z[1..n]\nKi: db∈N\nFv: elsoUres:Z[]->N,\nelsoUres(t)={KERES(j=1..n,t[j]=0).2, ha KERES(j=1..n,t[j]=0).1; n egyébként}\nEf: -\nUf: db=elsoUres(pontok)\n",
        "n: 4\npontok: [3, 0, 2, 0]\ndb: 2\n",
    ),
    (
        "a function defined by cases",
        "In: n∈N, arr∈C[1..n]\nOut: adev∈S\nFv: set: Z x Z -> S, set(adam, eva) = {\n  \"EVA\", if eva > adam;\n  \"ADAM\", if adam > eva;\n  \"DONTETLEN\" otherwise\n}\nPre: n ≥ 1\nPost: adev = set(COUNT(i=1..n, arr[i] = 'A'), COUNT(i=1..n, arr[i] = 'E'))\n",
        "n: 9\narr: ['A','E','A','E','A','E','A','E','E']\nadev: \"EVA\"\n",
    ),
];

fn passes(program: &Program, spec_text: &str, test: &str) -> Result<(), String> {
    let spec = parse(spec_text).map_err(|e| e[0].title.clone())?;
    let runner = Runner::new(program, &spec).map_err(|v| v.message)?;
    let v = runner.test(test, &AtomicBool::new(false));
    if v.pass { Ok(()) } else { Err(v.message) }
}

#[test]
fn from_spec_structograms_pass_their_tests() {
    // the baseline: what To Stuki is compared with
    for (name, spec_text, test) in CASES {
        let spec = parse(spec_text).unwrap_or_else(|e| panic!("{name}: {}", e[0].title));
        let program = from_spec(&spec, "T").program;
        passes(&program, spec_text, test).unwrap_or_else(|e| panic!("{name}: From spec: {e}"));
    }
}

#[test]
fn to_stuki_of_the_generated_program_passes_the_tests() {
    let mut failures = vec![];
    for (name, spec_text, test) in CASES {
        let spec = parse(spec_text).unwrap_or_else(|e| panic!("{name}: {}", e[0].title));
        let ctx = Context::from_spec(&spec);
        for inputs in [Inputs::Console, Inputs::Test] {
            for friendly in [false, true] {
                for functions in [false, true] {
                    let mut layout = IoLayout::default();
                    layout.friendly = friendly;
                    let how =
                        format!("{name}: {inputs:?} friendly={friendly} functions={functions}");
                    let code = match convert_opts(
                        spec_text,
                        "T",
                        &Program::default(),
                        test,
                        inputs,
                        &layout,
                        functions,
                    ) {
                        Ok(c) => c.code,
                        Err(_) => {
                            failures.push(format!("{how}: no C# program"));
                            continue;
                        }
                    };
                    let converted = match from_csharp_with(&code, &ctx) {
                        Ok(c) => c,
                        Err(e) => {
                            failures.push(format!("{how}: {e}"));
                            continue;
                        }
                    };
                    if !converted.unrunnable.is_empty() {
                        failures.push(format!("{how}: can't run {:?}", converted.unrunnable));
                    }
                    if let Err(e) = passes(&converted.program, spec_text, test) {
                        failures.push(format!("{how}: {e}"));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_function_defined_by_cases_computes_its_branch() {
    let (_, spec_text, test) = CASES
        .iter()
        .find(|c| c.0 == "a function defined by cases")
        .unwrap();
    let spec = parse(spec_text).unwrap();
    let built = from_spec(&spec, "T");
    assert!(built.unset.is_empty());
    let runner = Runner::new(&built.program, &spec).unwrap();
    let v = runner.test(test, &AtomicBool::new(false));
    assert!(v.pass, "{}", v.message);
    assert_eq!(v.values, [("adev".to_string(), "\"EVA\"".to_string())]);
    // 4 A and 5 E → EVA; equal counts → the `otherwise` branch
    let tie = test
        .replace("'A','E','A','E','A','E','A','E','E'", "'A','E'")
        .replace("n: 9", "n: 2");
    let v = runner.test(&tie, &AtomicBool::new(false));
    assert!(v.pass, "{}", v.message);
    assert_eq!(
        v.values,
        [("adev".to_string(), "\"DONTETLEN\"".to_string())]
    );
}
