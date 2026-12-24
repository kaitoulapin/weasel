//! The primitive grammar of Boost's wide text archive (version 20).
pub(super) struct Writer {
    output: Vec<u16>,
}

impl Writer {
    pub fn new() -> Self {
        let mut result = Self {
            output: Vec::with_capacity(1024),
        };
        result
            .output
            .extend("22 serialization::archive 20".encode_utf16());
        // Root object: tracking disabled, class version zero.
        result.metadata();
        result
    }

    fn space(&mut self) {
        self.output.push(u16::from(b' '));
    }

    fn unsigned(&mut self, mut value: usize) {
        // A usize has at most 20 decimal digits on supported architectures.
        let mut digits = [0u16; 20];
        let mut pos = digits.len();
        loop {
            pos -= 1;
            digits[pos] = u16::from(b'0') + (value % 10) as u16;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        self.output.extend_from_slice(&digits[pos..]);
    }

    pub fn number(&mut self, value: i32) {
        self.space();
        if value < 0 {
            self.output.push(u16::from(b'-'));
        }
        self.unsigned(value.unsigned_abs() as usize);
    }

    pub fn text(&mut self, value: &[u16]) {
        self.space();
        self.unsigned(value.len());
        self.space();
        self.output.extend_from_slice(value);
    }

    pub fn metadata(&mut self) {
        self.number(0);
        self.number(0);
    }

    pub fn count(&mut self, value: usize) {
        self.space();
        self.unsigned(value);
        self.number(0); // item version
    }

    pub fn finish(self) -> Vec<u16> {
        // The original stream is captured before the Boost archive destructor
        // writes a final newline. Preserve that exact payload boundary.
        self.output
    }
}
