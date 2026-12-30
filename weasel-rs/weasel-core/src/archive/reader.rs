//! Bounded primitive grammar of the legacy wide-text archive. No platform IO.
use super::ArchiveError;

pub(crate) struct Reader<'a> {
    input: &'a [u16],
}

impl<'a> Reader<'a> {
    pub(crate) fn new(input: &'a [u16]) -> Result<Self, ArchiveError> {
        let mut reader = Self { input };
        if !reader
            .text()?
            .iter()
            .copied()
            .eq("serialization::archive".encode_utf16())
        {
            return Err(ArchiveError::InvalidSignature);
        }
        let version = reader.number()?;
        if !(18..=20).contains(&version) {
            return Err(ArchiveError::UnsupportedVersion(version));
        }
        reader.metadata()?;
        Ok(reader)
    }

    pub(crate) fn metadata(&mut self) -> Result<(), ArchiveError> {
        self.zero()?;
        self.zero()
    }

    pub(crate) fn number(&mut self) -> Result<i32, ArchiveError> {
        self.skip_space();
        let negative = self.input.first() == Some(&u16::from(b'-'));
        if negative {
            self.input = self.input.get(1..).ok_or(ArchiveError::Truncated)?;
        }
        let max = i32::MAX as u64 + u64::from(negative);
        let magnitude = self.unsigned(max)?;
        let signed = i64::try_from(magnitude).map_err(|_| ArchiveError::IntegerOverflow)?;
        i32::try_from(if negative { -signed } else { signed })
            .map_err(|_| ArchiveError::IntegerOverflow)
    }

    pub(crate) fn flag(&mut self) -> Result<bool, ArchiveError> {
        match self.number()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(ArchiveError::InvalidBoolean(other)),
        }
    }

    pub(crate) fn enum_number(
        &mut self,
        name: &'static str,
        allowed: impl FnOnce(i32) -> bool,
    ) -> Result<i32, ArchiveError> {
        let value = self.number()?;
        if allowed(value) {
            Ok(value)
        } else {
            Err(ArchiveError::InvalidEnum { name, value })
        }
    }

    pub(crate) fn count(&mut self) -> Result<usize, ArchiveError> {
        self.skip_space();
        let count = usize::try_from(self.unsigned(self.input.len() as u64)?)
            .map_err(|_| ArchiveError::ImpossibleCount)?;
        self.zero()?;
        // Every encoded vector element needs at least four UTF-16 units.
        // Reject impossible counts before allocating storage.
        if count > self.input.len() / 4 {
            return Err(ArchiveError::ImpossibleCount);
        }
        Ok(count)
    }

    fn text(&mut self) -> Result<&'a [u16], ArchiveError> {
        self.skip_space();
        let count = usize::try_from(self.unsigned(self.input.len() as u64)?)
            .map_err(|_| ArchiveError::Truncated)?;
        let (_, tail) = self.input.split_first().ok_or(ArchiveError::Truncated)?;
        // Exactly one delimiter. Remaining whitespace, NULs and unpaired
        // surrogates are data and cannot be normalized.
        let (value, remaining) = tail
            .split_at_checked(count)
            .ok_or(ArchiveError::Truncated)?;
        self.input = remaining;
        Ok(value)
    }

    pub(crate) fn owned_text(&mut self) -> Result<Vec<u16>, ArchiveError> {
        let text = self.text()?;
        let mut value = Vec::new();
        value
            .try_reserve_exact(text.len())
            .map_err(|_| ArchiveError::Allocation)?;
        value.extend_from_slice(text);
        Ok(value)
    }

    pub(crate) fn finish(mut self) -> Result<(), ArchiveError> {
        self.skip_space();
        if self.input.is_empty() {
            Ok(())
        } else {
            Err(ArchiveError::TrailingData)
        }
    }

    fn zero(&mut self) -> Result<(), ArchiveError> {
        if self.number()? == 0 {
            Ok(())
        } else {
            Err(ArchiveError::InvalidMetadata)
        }
    }

    fn skip_space(&mut self) {
        while let Some((&unit, remaining)) = self.input.split_first() {
            if !space(unit) {
                break;
            }
            self.input = remaining;
        }
    }

    fn unsigned(&mut self, limit: u64) -> Result<u64, ArchiveError> {
        let mut value = 0u64;
        let mut count = 0usize;
        for &unit in self.input {
            if !(u16::from(b'0')..=u16::from(b'9')).contains(&unit) {
                break;
            }
            let digit = u64::from(unit - u16::from(b'0'));
            value = value
                .checked_mul(10)
                .and_then(|n| n.checked_add(digit))
                .filter(|&n| n <= limit)
                .ok_or(ArchiveError::IntegerOverflow)?;
            count += 1;
        }
        if count == 0 || self.input.get(count).is_some_and(|&unit| !space(unit)) {
            return Err(ArchiveError::InvalidNumber);
        }
        self.input = self.input.get(count..).ok_or(ArchiveError::Truncated)?;
        Ok(value)
    }
}

fn space(unit: u16) -> bool {
    unit == u16::from(b' ') || (u16::from(b'\t')..=u16::from(b'\r')).contains(&unit)
}
