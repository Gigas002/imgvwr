use super::*;

#[test]
fn padded_row_aligns_to_wgpu_copy_alignment() {
    assert_eq!(padded_row_bytes(1), wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    assert_eq!(padded_row_bytes(64), 256);
    assert_eq!(padded_row_bytes(65), 512);
}
