//! Prints the status of the first connected Brother QL printer.
fn main() {
    let printers = brother_ql::discover();
    println!("found: {printers:?}");
    let mut p = match brother_ql::Printer::open_first() {
        Ok(p) => p,
        Err(e) => return eprintln!("error: {e}"),
    };
    match p.status() {
        Ok(s) => println!("{s:#?}"),
        Err(e) => eprintln!("error: {e}"),
    }
}
