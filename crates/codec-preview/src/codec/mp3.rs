use super::{Backend, RATE};
use crate::Stereo;
use rusty_mp3::encode::lametag::{DECODER_DELAY, ENCODER_DELAY};
use rusty_mp3::header::FrameHeader;
use rusty_mp3::{encoder_header, Mp3Decode, Mp3Encode};

const FRAME: usize = 1152;

pub(super) struct Mp3 {
    encoder: Mp3Encode,
    decoder: Mp3Decode,
    header: FrameHeader,
    pcm: [[f32; FRAME]; 2],
    used: usize,
}

impl Mp3 {
    pub(super) fn new(bitrate: u32) -> Option<Self> {
        Some(Self {
            encoder: Mp3Encode::new(),
            decoder: Mp3Decode::new(),
            header: encoder_header(RATE, 2, bitrate).ok()?,
            pcm: [[0.0; FRAME]; 2],
            used: 0,
        })
    }

    fn roundtrip(&mut self, decoded: &mut Vec<Stereo>) -> Option<()> {
        // This frame API emits immediately. The file encoder's reservoir mode
        // buffers frames until the stream ends.
        let packet = self
            .encoder
            .encode_frame(&self.header, &self.pcm, None)
            .ok()?;
        let header = FrameHeader::parse(packet.get(..4)?.try_into().ok()?).ok()?;
        let side_start = 4 + if header.crc_protected { 2 } else { 0 };
        let main_start = side_start + header.side_info_len();
        let pcm = self
            .decoder
            .decode_frame(
                &header,
                packet.get(side_start..main_start)?,
                packet.get(main_start..)?,
            )
            .ok()?;
        let (frames, _) = pcm.as_chunks::<2>();
        if pcm.len() != FRAME * 2 {
            return None;
        }
        decoded.extend_from_slice(frames);
        Some(())
    }
}

impl Backend for Mp3 {
    fn delay(&self) -> usize {
        ENCODER_DELAY + DECODER_DELAY
    }

    fn feed(&mut self, input: &[Stereo], decoded: &mut Vec<Stereo>) -> Option<()> {
        for &[left, right] in input {
            self.pcm[0][self.used] = left;
            self.pcm[1][self.used] = right;
            self.used += 1;
            if self.used == FRAME {
                self.used = 0;
                self.roundtrip(decoded)?;
            }
        }
        Some(())
    }
}
