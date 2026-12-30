#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::Read;
    #[cfg(feature = "stream")]
    use xdelta3::stream::*;
    use xdelta3::*;

    #[cfg(feature = "stream")]
    fn encode2(input: &[u8], src: &[u8]) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        futures::executor::block_on(encode_async(input, src, &mut out)).expect("failed to decode");
        Some(out)
    }

    #[cfg(feature = "stream")]
    fn decode2(input: &[u8], src: &[u8]) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        futures::executor::block_on(decode_async(input, src, &mut out)).expect("failed to decode");
        Some(out)
    }

    fn check_decode(input: &[u8], src: &[u8]) -> Vec<u8> {
        let out_mem = decode(input, src).expect("Failed to decode");
        #[cfg(feature = "stream")]
        {
            let out_async = decode2(input, src).expect("Failed to decode");
            assert_eq!(out_mem, out_async);
        }
        out_mem
    }

    #[test]
    fn basic_recoding() {
        let result =
            encode(&[1, 2, 3, 4, 5, 6, 7], &[1, 2, 4, 4, 7, 6, 7]).expect("failed to encode");
        let recode = check_decode(&result, &[1, 2, 4, 4, 7, 6, 7]);
        assert_eq!(&recode, &[1, 2, 3, 4, 5, 6, 7]);
    }

    fn read_file(filename: &str) -> Vec<u8> {
        let mut file = File::open(filename).expect("Failed to open file");
        let mut data = Vec::new();

        file.read_to_end(&mut data).expect("Failed to read file");

        data
    }

    #[test]
    fn xdelta_own_test() {
        let fixure_path = "xdelta3/xdelta3/examples/iOS/xdelta3-ios-test/xdelta3-ios-test/";
        let original_data = read_file(&format!("{}/{}", fixure_path, "file_v1.bin"));
        let correct_data = read_file(&format!("{}/{}", fixure_path, "file_v2.bin"));
        let patch_data = read_file(&format!("{}/{}", fixure_path, "file_v1_to_v2.bin"));

        let patched_data = check_decode(&patch_data, &original_data);
        assert_eq!(patched_data, correct_data);
    }

    #[test]
    #[cfg(feature = "stream")]
    fn round_trip_test() {
        let fixure_path = "xdelta3/xdelta3/examples/iOS/xdelta3-ios-test/xdelta3-ios-test/";
        let source = read_file(&format!("{}/{}", fixure_path, "file_v1.bin"));
        let input = read_file(&format!("{}/{}", fixure_path, "file_v2.bin"));

        let patch_sync = encode(&input, &source).expect("failed to encode");
        assert_eq!(input, check_decode(&patch_sync, &source));

        let patch_async = encode2(&input, &source).expect("failed to encode");
        assert_eq!(input, check_decode(&patch_async, &source));
    }

    #[test]
    fn encode_with_options_default_matches_encode_with_output_len() {
        let fixure_path = "xdelta3/xdelta3/examples/iOS/xdelta3-ios-test/xdelta3-ios-test/";
        let source = read_file(&format!("{}/{}", fixure_path, "file_v1.bin"));
        let input = read_file(&format!("{}/{}", fixure_path, "file_v2.bin"));
        let output_len = (input.len() + 4096) as u32;

        let baseline =
            encode_with_output_len(&input, &source, output_len).expect("baseline encode failed");
        let with_default =
            encode_with_options(&input, &source, output_len, EncodeOptions::default())
                .expect("default options encode failed");

        assert_eq!(baseline, with_default);
    }

    #[test]
    fn encode_with_options_all_compression_levels_round_trip() {
        let fixure_path = "xdelta3/xdelta3/examples/iOS/xdelta3-ios-test/xdelta3-ios-test/";
        let source = read_file(&format!("{}/{}", fixure_path, "file_v1.bin"));
        let input = read_file(&format!("{}/{}", fixure_path, "file_v2.bin"));
        let output_len = (input.len() + 4096) as u32;

        for level in [
            CompressionLevel::Default,
            CompressionLevel::Level1,
            CompressionLevel::Level2,
            CompressionLevel::Level3,
            CompressionLevel::Level6,
            CompressionLevel::Level9,
        ] {
            let options = EncodeOptions::new().with_compression_level(level);
            let delta = encode_with_options(&input, &source, output_len, options)
                .unwrap_or_else(|e| panic!("encode failed for {:?}: {:?}", level, e));
            let decoded = decode_with_output_len(&delta, &source, input.len() as u32)
                .unwrap_or_else(|e| panic!("decode failed for {:?}: {:?}", level, e));
            assert_eq!(decoded, input, "round-trip mismatch for {:?}", level);
        }
    }

    #[test]
    fn encode_with_options_checksum_detects_corruption() {
        let src: Vec<u8> = (0..4096).map(|i| (i % 251) as u8).collect();
        let mut input = src.clone();
        input[100] ^= 0xff;
        input[2048] ^= 0x55;
        let output_len = (input.len() + 4096) as u32;

        let options = EncodeOptions::new()
            .with_compression_level(CompressionLevel::Level2)
            .with_checksum(true);
        let delta = encode_with_options(&input, &src, output_len, options)
            .expect("checksummed encode failed");

        let decoded = decode_with_output_len(&delta, &src, input.len() as u32)
            .expect("checksummed decode failed");
        assert_eq!(decoded, input);

        // Flip every byte of the delta one at a time: none may silently decode to wrong data.
        for idx in 0..delta.len() {
            let mut corrupted = delta.clone();
            corrupted[idx] ^= 0x01;
            if let Ok(out) = decode_with_output_len(&corrupted, &src, input.len() as u32) {
                assert_eq!(
                    out, input,
                    "corrupted byte at index {} silently decoded to wrong output",
                    idx
                );
            }
        }
    }

    #[test]
    fn encode_with_options_insufficient_output_length() {
        let src = vec![0u8; 256];
        let input = vec![1u8; 256];
        let err = encode_with_options(
            &input,
            &src,
            4,
            EncodeOptions::new().with_compression_level(CompressionLevel::Level2),
        )
        .unwrap_err();
        assert!(matches!(err, Error::InsufficientOutputLength));
    }
}
