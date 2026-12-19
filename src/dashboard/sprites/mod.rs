//! Embedded animated sprites and Kitty graphics rendering.

pub mod catalog;
pub mod kitty;

pub use catalog::{SpriteChoices, SpriteVariant, all_variants, variants_for};
pub use kitty::{
    DELETE_ALL_SEQ, KittySpriteBank, RgbaFrame, base64_encode, decode_gif, encode_upload_sequences,
    placeholder_cell,
};
