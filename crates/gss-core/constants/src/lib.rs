pub mod cli {
    pub mod args;
}

pub mod operations {
    pub mod logging;
    pub mod properties;
    pub mod settings;
    pub mod thresholds;
    pub mod versions;
}

pub mod stores {
    pub mod gog;
    pub mod microsoft_store;
    pub mod search;
    pub mod steam;
}

pub mod notifications {
    pub mod email;
}

pub mod icons;
