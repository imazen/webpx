use crate::{Error, Pulse, Result, Stop, StopReason, at};

#[cfg(feature = "decode")]
mod decode;
#[cfg(feature = "encode")]
mod encode;
#[cfg(feature = "decode")]
pub use decode::{DecodeConfig, DecodeRequest, UpsamplingMethod};
#[cfg(feature = "encode")]
pub use encode::{EncodeRequest, LosslessConfig, LossyConfig};

#[derive(Default)]
struct Control<'a> {
    stop: Option<&'a dyn Stop>,
    pulse: Option<&'a dyn Pulse>,
}

impl Stop for Control<'_> {
    fn check(&self) -> core::result::Result<(), StopReason> {
        if let Some(stop) = self.stop {
            stop.check()?;
        }
        if let Some(pulse) = self.pulse {
            pulse.check()?;
        }
        Ok(())
    }

    fn should_stop(&self) -> bool {
        self.stop.is_some_and(Stop::should_stop) || self.pulse.is_some_and(Stop::should_stop)
    }
}

impl Control<'_> {
    fn run<T>(&self, units: u64, work: impl FnOnce() -> Result<T>) -> Result<T> {
        self.check().map_err(|e| at!(Error::Stopped(e)))?;
        if let Some(pulse) = self.pulse {
            let _ = pulse.set_total(how_far::Total::Exact(units));
        }
        let output = work()?;
        self.check().map_err(|e| at!(Error::Stopped(e)))?;
        if let Some(pulse) = self.pulse {
            pulse.advance(units);
        }
        Ok(output)
    }
}
