//! T3 组用例(docs/M0-详细设计.md §8.2)。

use map_core::{
    chunk_file_name, parse_chunk_file_name, read_chunk, write_chunk, Chunk, ChunkCoord,
    FormatError, TILES_PER_CHUNK,
};

#[test]
fn file_round_trip() {
    let dir = tempfile::tempdir().expect("tempdir failed");
    let path = dir.path().join("c_0032_0017.bin");

    let mut chunk = Chunk::new(ChunkCoord { cx: 32, cy: 17 });
    for i in 0..TILES_PER_CHUNK {
        chunk.terrain[i] = (i % 251) as u8;
        chunk.region[i] = (i % 65531) as u16;
    }
    chunk.flags[4095] = 0b11;

    write_chunk(&path, &chunk).expect("write_chunk failed");
    let decoded = read_chunk(&path).expect("read_chunk failed");
    assert_eq!(*decoded, *chunk);
}

#[test]
fn read_missing_file() {
    let dir = tempfile::tempdir().expect("tempdir failed");
    let path = dir.path().join("does_not_exist.bin");
    assert!(matches!(read_chunk(&path), Err(FormatError::Io(_))));
}

#[test]
fn file_name_round_trip() {
    let coord = ChunkCoord { cx: 32, cy: 17 };
    assert_eq!(chunk_file_name(coord), "c_0032_0017.bin");

    // 正反互逆(带后缀与不带后缀均可解析)。
    assert_eq!(parse_chunk_file_name("c_0032_0017.bin").unwrap(), coord);
    assert_eq!(parse_chunk_file_name("c_0032_0017").unwrap(), coord);
    // 不足 4 位允许解析,按数值。
    assert_eq!(parse_chunk_file_name("c_32_17").unwrap(), coord);
    assert_eq!(
        parse_chunk_file_name(&chunk_file_name(coord)).unwrap(),
        coord
    );

    // 非法输入返回 BadFileName。
    assert!(matches!(
        parse_chunk_file_name("x_1_2.bin"),
        Err(FormatError::BadFileName(_))
    ));
    assert!(matches!(
        parse_chunk_file_name("c_32.bin"),
        Err(FormatError::BadFileName(_))
    ));
    assert!(matches!(
        parse_chunk_file_name("c_32_17_9.bin"),
        Err(FormatError::BadFileName(_))
    ));
    assert!(matches!(
        parse_chunk_file_name(""),
        Err(FormatError::BadFileName(_))
    ));
    // 超出 u16 值域。
    assert!(matches!(
        parse_chunk_file_name("c_99999_0017.bin"),
        Err(FormatError::BadFileName(_))
    ));
}
