//! One sound at a time through the Windows wave API. Windows mixes the voices.

use std::mem::size_of;

use windows_sys::Win32::Media::Audio::{
    waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader,
    waveOutWrite, CALLBACK_NULL, HWAVEOUT, WAVEFORMATEX, WAVEHDR, WAVERR_STILLPLAYING,
    WAVE_FORMAT_PCM, WAVE_MAPPER, WHDR_BEGINLOOP, WHDR_ENDLOOP,
};

use super::RATE;

const HEADER_SIZE: u32 = size_of::<WAVEHDR>() as u32;

/// Both parts stay at the same address while Windows reads them.
struct Playing {
    header: Box<WAVEHDR>,
    _samples: Vec<i16>,
}

pub struct Voice {
    device: HWAVEOUT,
    playing: Option<Playing>,
    /// The device was unplugged or stopped working.
    broken: bool,
}

impl Voice {
    /// Returns `None` when there is no sound device.
    pub fn open() -> Option<Self> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut device = std::ptr::null_mut();
        // SAFETY: both pointers are valid for the call, and there is no callback.
        let result = unsafe { waveOutOpen(&mut device, WAVE_MAPPER, &format, 0, 0, CALLBACK_NULL) };
        (result == 0).then_some(Self {
            device,
            playing: None,
            broken: false,
        })
    }

    /// Whether it does not play now. This is also true for a voice that does not work any more.
    pub fn is_idle(&mut self) -> bool {
        if let Some(playing) = &mut self.playing {
            // SAFETY: the header was prepared for this device.
            match unsafe { waveOutUnprepareHeader(self.device, &mut *playing.header, HEADER_SIZE) }
            {
                0 => self.playing = None,
                WAVERR_STILLPLAYING => return false,
                // Dropping this voice releases the header.
                _ => self.broken = true,
            }
        }
        true
    }

    /// Starts a sound. The voice must be idle. Returns false when the device does not work.
    pub fn play(&mut self, samples: Vec<i16>) -> bool {
        self.repeat(samples, 1)
    }

    /// Like `play`, with nothing to hear.
    pub fn play_silence(&mut self, seconds: u32) -> bool {
        self.repeat(vec![0; RATE as usize], seconds)
    }

    fn repeat(&mut self, mut samples: Vec<i16>, times: u32) -> bool {
        if self.broken {
            return false;
        }
        // SAFETY: zero is valid for every field of this struct.
        let mut header: Box<WAVEHDR> = Box::new(unsafe { std::mem::zeroed() });
        header.lpData = samples.as_mut_ptr().cast();
        header.dwBufferLength = (samples.len() * 2) as u32;
        // SAFETY: the header and its samples are kept until Windows is done with them.
        unsafe {
            if waveOutPrepareHeader(self.device, &mut *header, HEADER_SIZE) != 0 {
                return false;
            }
            header.dwFlags |= WHDR_BEGINLOOP | WHDR_ENDLOOP;
            header.dwLoops = times;
            let started = waveOutWrite(self.device, &mut *header, HEADER_SIZE) == 0;
            self.playing = Some(Playing {
                header,
                _samples: samples,
            });
            started
        }
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        // SAFETY: resetting ends playback, so the header can be released before the device.
        unsafe {
            waveOutReset(self.device);
            if let Some(playing) = &mut self.playing {
                waveOutUnprepareHeader(self.device, &mut *playing.header, HEADER_SIZE);
            }
            waveOutClose(self.device);
        }
    }
}
