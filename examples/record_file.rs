//! Records of one size: jump straight to the one you want.
use plato_tile_encoder::{decode_binary, encode_binary, EncodedTile};
use std::io::{Read, Seek, SeekFrom, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("tiles-{}.bin", std::process::id()));
    let mut file = std::fs::File::create(&path)?;
    for (id, answer) in [("t1", "4.2 m"), ("t2", "north"), ("t3", "6 knots")] {
        let tile = EncodedTile::new(id, "?", answer, &["boat"], "nav", 0.9);
        file.write_all(&encode_binary(&tile)?)?;
    }
    drop(file);

    let mut file = std::fs::File::open(&path)?;
    println!("file size: {} bytes", file.metadata()?.len());
    let mut record = [0u8; 384];
    file.seek(SeekFrom::Start(2 * 384))?;
    file.read_exact(&mut record)?;
    let tile = decode_binary(&record).ok_or("not a tile")?;
    println!("third record: {} = {}", tile.id, tile.answer);
    std::fs::remove_file(&path)?;
    Ok(())
}
