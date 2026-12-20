fn open(s: &mut Session) {
    s.send(Intent::Open(String::new()));
    s.send(Intent::Undo);
}

fn show(row: &Row) -> String {
    row.label.clone()
}

fn on(event: Event) {
    if let Event::Saved(path) = event {
        println!("{path}");
    }
}
