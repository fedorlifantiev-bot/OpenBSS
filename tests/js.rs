use openbss::js::{Limits, evaluate};
use std::time::Duration;

#[test]
fn expressions_functions_and_loops() {
    let script = "function sum(n) { let s=0; for(let i=0; i<=n; i++) { if(i%2===0) continue; s+=i; } return s; } let a=sum(7); while (a<20) {++a;} console.log('value',a); const twice=x=>x*2; false && missing(); twice(a)+1";
    let result = evaluate(script, Limits::default()).unwrap();
    assert_eq!(result.log, ["value 20"]);
    assert_eq!(result.value, "41");
    assert_eq!(
        evaluate(
            "function f(n){ if(n<=1)return 1; else return n*f(n-1); } f(6)",
            Limits::default()
        )
        .unwrap()
        .value,
        "720"
    );
}

#[test]
fn errors_and_resource_limits() {
    for code in [
        "while(true){}",
        "function loop(){return loop()} loop()",
        "let s='xx';while(true){s+=s}",
        "const x=4;x++",
        "let = 7",
        "console.log('oops'",
        "for(;;){}",
    ] {
        assert!(
            evaluate(
                code,
                Limits {
                    steps: 1000,
                    ..Limits::default()
                }
            )
            .is_err(),
            "{code}"
        );
    }
    assert!(
        evaluate(
            "1+2",
            Limits {
                timeout: Duration::ZERO,
                ..Limits::default()
            }
        )
        .unwrap_err()
        .contains("времени")
    );
    assert!(evaluate(&"(".repeat(2000), Limits::default()).is_err());
    assert!(
        evaluate(
            "let s='a';while(true){s+=s}",
            Limits {
                bytes: 100,
                ..Limits::default()
            }
        )
        .unwrap_err()
        .contains("памяти")
    );
}
