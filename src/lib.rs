// TODO: implement my own regex package; need more info on borrowing/boxes/refcounted to make it
// work though
// pub mod regex;
pub mod compile;
pub mod gex;
pub mod matcher;
pub mod operators;
pub mod railroad;
pub mod tokenize;

#[cfg(test)]
mod test_util;
