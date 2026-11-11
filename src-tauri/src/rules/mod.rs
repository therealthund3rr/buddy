// Rules: loads `guidelines.toml` and turns activity samples into due reminders.
// Two files, one job each: `guidelines` reads and checks the values, `engine` counts time with them.

pub mod engine;
pub mod guidelines;
