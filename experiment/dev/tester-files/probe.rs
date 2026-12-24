use locking::{lock, DateOrder, Language};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = std::fs::read_to_string(&a[2]).unwrap();
    for l in t.lines().filter(|l| !l.trim().is_empty()) {
        if a[1] == "lock" {
            match lock(l, None::<DateOrder>) { Ok(s) => println!("OK\t{l}\t{}", s.text_for_model()), Err(e) => println!("REF\t{l}\t{e:?}") }
        } else {
            let (en, es) = l.split_once('|').expect(l);
            match lock(en.trim(), None) {
                Err(e) => println!("LOCKREF\t{}\t{}\t{e:?}", en.trim(), es.trim()),
                Ok(s) => match s.verify(es.trim(), Language::Spanish) {
                    Ok(v) => println!("PASS\t{}\t{}\t{}", en.trim(), es.trim(), v.text()),
                    Err(e) => println!("REJECT\t{}\t{}\t{e:?}", en.trim(), es.trim()),
                },
            }
        }
    }
}
