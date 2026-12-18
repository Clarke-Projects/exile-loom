// Keep player-facing details readable. The raw record remains available on request.
pub fn clean_game_text(s: &str) -> String {
    let mut out = String::new();
    let mut tail = s;
    while let Some((before, rest)) = tail.split_once('[') {
        out.push_str(before);
        if let Some((tag, after)) = rest.split_once(']') {
            out.push_str(tag.rsplit('|').next().unwrap_or(tag));
            tail = after;
        } else {
            out.push('[');
            out.push_str(rest);
            return out;
        }
    }
    out.push_str(tail);
    out
}
