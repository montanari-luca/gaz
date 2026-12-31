#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Composition {
    Prepend,
    Append,
    Wrap,
    Replace,
}

impl Composition {
    pub fn parse(name: &str) -> Option<Composition> {
        match name {
            "prepend" => Some(Composition::Prepend),
            "append" => Some(Composition::Append),
            "wrap" => Some(Composition::Wrap),
            "replace" => Some(Composition::Replace),
            _ => None,
        }
    }
}
