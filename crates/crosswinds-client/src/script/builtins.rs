macro_rules! builtins {
    ($($name:literal),+ $(,)?) => {
        pub(super) const ALL: &[(&str, &str)] = &[
            $(($name, include_str!(concat!("../../../../share/scripts/builtins/", $name, ".crosswinds-script")))),+
        ];
    }
}

builtins![
    "check-sidestep-mana",
    "defeat-stormway-bot",
    "destroy-outer-mid-tower",
    "scout-high-road",
    "scout-low-docks",
    "walk-down-mid-lane-and-shoot-minions",
];
