pub const LOADING_FRAMES_SIZE: usize = 4;

// Search
pub const SKIP_STORE_SELECTION: usize = usize::MAX;
pub static MAX_RESULTS: usize = 20;

// Files
pub const FALLBACK_LOG: &str = "temp.log";
pub const NO_IMAGE: &[u8] = include_bytes!("../../resources/no_image.png");
pub static IMAGE_FROM_URL_TIMEOUT: u64 = 90;

// Logging
pub const BATCH_LIMIT: usize = 10;
pub const DEFAULT_LOGS_PER_PAGE: usize = 20;
pub const DEFAULT_MAX_CACHED_HISTORICAL_LOGS: usize = 5;
pub const DEFAULT_PAGES_PER_WINDOW: usize = 20;
pub const DEFAULT_ENTRIES_PER_WINDOW: usize = DEFAULT_LOGS_PER_PAGE * DEFAULT_PAGES_PER_WINDOW;

// Fun Icons
pub const CLOSED_EYES: &str = ">_<";
pub const OPEN_EYES: &str = "0_0";

// Images
pub const DEFAULT_IMG_HEIGHT: f32 = 100.0;
pub const DEFAULT_SPINNER_SIZE: f32 = 6.0;
