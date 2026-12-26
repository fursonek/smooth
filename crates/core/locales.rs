#[derive(Clone, Copy)]
pub(crate) enum Plural {
    Invariant,
    OneOther,
    Polish,
}

languages! {
    Pl   => ("pl",    "Polski",   Polish),
    ZhTw => ("zh-tw", "繁體中文", Invariant),
    ZhCn => ("zh-cn", "简体中文", Invariant),
    Ja   => ("ja",    "日本語",   Invariant),
    Ko   => ("ko",    "한국어",   Invariant),
}
