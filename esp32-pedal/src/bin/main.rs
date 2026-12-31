#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![allow(
    renamed_and_removed_lints,
    reason = "nightly clippy renamed `large_stack_frames` to `large_unopt_stack_frames`; the old name works on both"
)]
#![deny(clippy::large_stack_frames)]

use alloc::boxed::Box;
use alloc::vec;
use defmt::error;
use esp_hal::clock::CpuClock;
use esp_hal::delay::Delay;
use esp_hal::gpio::{Flex, Output};
use esp_hal::i2s::master::{Channels, I2s, TdmConfig};
use esp_hal::time::Rate;
use esp_hal::{dma_rx_stream_buffer, dma_tx_stream_buffer, main};
use esp32_pedal::{ClippingGain, Dsp};

#[panic_handler]
fn panic(panic_info: &core::panic::PanicInfo) -> ! {
    error!("{}", panic_info);
    loop {}
}

extern crate alloc;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

const I24_TO_F32: f32 = 1f32 / ((1 << 23) as f32);
const F32_TO_I32: f32 = (1 << 31) as f32;

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[main]
fn main() -> ! {
    // generator version: 1.3.0
    // generator parameters: --chip esp32s3 -o esp32s3-wroom-1-psram -o unstable-hal -o alloc -o log -o neovim

    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    // Logs on USB-Serial-JTAG. `esp_log::init_uart!` logs on UART0 instead.
    esp_log::init_usb!(peripherals);

    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: esp_bootloader_esp_idf::RECLAIMED_MEMORY_SIZE);

    // The following pins are used to bootstrap the chip. They are available
    // for use, but check the datasheet of the module for more information on them.
    // - GPIO0
    // - GPIO3
    // - GPIO45
    // - GPIO46
    // These GPIO pins are in use by some feature of the module and should not be used.
    let _ = peripherals.GPIO26;
    let _ = peripherals.GPIO27;
    let _ = peripherals.GPIO28;
    let _ = peripherals.GPIO29;
    let _ = peripherals.GPIO30;
    let _ = peripherals.GPIO31;
    let _ = peripherals.GPIO32;

    let _delay = Delay::new();
    let mut dsp = Dsp {
        fx: vec![
            Box::new(ClippingGain::new(400.0)),
            Box::new(ClippingGain::new(0.2)),
        ],
    };

    // rx

    // 15 bck
    // 16 out
    // 17 lrc
    // 18 sck

    let i2s0 = I2s::new(
        peripherals.I2S0,
        peripherals.DMA_CH0,
        TdmConfig::new_tdm_philips()
            .with_sample_rate(Rate::from_khz(48))
            .with_data_format(esp_hal::i2s::master::DataFormat::Data32Channel32)
            .with_endianness(esp_hal::i2s::master::Endianness::BigEndian)
            .with_channels(Channels::STEREO),
    )
    .unwrap()
    .with_mclk(peripherals.GPIO18);

    let i2s_rx = i2s0
        .i2s_rx
        .with_bclk(peripherals.GPIO15)
        .with_ws(peripherals.GPIO17)
        .with_din(peripherals.GPIO16)
        .build();

    let rx_buffer = dma_rx_stream_buffer!(4 * 256, 256);
    let mut rx_transfer = i2s_rx.read(rx_buffer).unwrap();
    let mut rcv = [0u8; 4096];

    // tx

    // 10 sd
    // 11 mc
    // 12 bck
    // 13 din
    // 14 ws

    let mut mute = Output::new(
        peripherals.GPIO10,
        esp_hal::gpio::Level::Low,
        Default::default(),
    );

    let i2s1 = I2s::new(
        peripherals.I2S1,
        peripherals.DMA_CH1,
        TdmConfig::new_tdm_philips()
            .with_sample_rate(Rate::from_khz(48))
            .with_data_format(esp_hal::i2s::master::DataFormat::Data32Channel32)
            .with_channels(Channels::STEREO),
    )
    .unwrap()
    .with_mclk(peripherals.GPIO11);

    let i2s_tx = i2s1
        .i2s_tx
        .with_bclk(peripherals.GPIO12)
        .with_ws(peripherals.GPIO14)
        .with_dout(peripherals.GPIO13)
        .build();

    let tx_buffer = dma_tx_stream_buffer!(16 * 256, 256);
    let mut tx_transfer = i2s_tx.write(tx_buffer).unwrap();

    mute.set_high();

    let mut samples_int = [0i32; 32];
    let mut samples = [0f32; 32];
    let mut bytes = [0u8; (32 * 8)];

    loop {
        // rx
        let avail = rx_transfer.available_bytes();

        if avail > 0 {
            rx_transfer.pop(&mut rcv[..avail]);
            // warn!("avail {}", avail);
            for (i, sample) in samples_int.iter_mut().enumerate() {
                *sample =
                    (u32::from_be_bytes(rcv[(i * 8)..(i * 8 + 4)].try_into().unwrap()) as i32) >> 8;
            }
            // panic!()
        }

        // processing
        for (i, sample) in samples_int.iter().enumerate() {
            samples[i] = *sample as f32 * I24_TO_F32;
        }
        dsp.process_slice(&mut samples);
        for (i, sample) in samples.iter().enumerate() {
            samples_int[i] = (*sample * F32_TO_I32) as i32 >> 3;
        }

        // export
        for (i, sample) in samples_int.iter().enumerate() {
            let sample_bytes = sample.to_le_bytes();
            bytes[i * 8] = sample_bytes[0];
            bytes[i * 8 + 1] = sample_bytes[1];
            bytes[i * 8 + 2] = sample_bytes[2];
            bytes[i * 8 + 3] = sample_bytes[3];
            bytes[i * 8 + 4] = sample_bytes[0];
            bytes[i * 8 + 5] = sample_bytes[1];
            bytes[i * 8 + 6] = sample_bytes[2];
            bytes[i * 8 + 7] = sample_bytes[3];
        }

        // tx
        let mut written = 0;
        while written < bytes.len() {
            if tx_transfer.available_bytes() > 0 {
                let out_written = tx_transfer.push(&bytes[written..]);
                written += out_written;
            }
        }
        // info!("{}", written);
    }

    // for inspiration have a look at the examples at https://github.com/esp-rs/esp-hal/tree/esp-hal-v1.1.0/examples
}

fn segment_number(leds: &mut [Flex; 5], delay: Delay, delay_time: u32, n: u8, left: bool) {
    let offset = if left { 0 } else { 7 };
    match n {
        0 => {
            for i in [1, 2, 3, 5, 6, 7] {
                segment_control(leds, i + offset, true);
                delay.delay_micros(delay_time);
                segment_control(leds, i + offset, false);
            }
        }
        1 => {
            for i in [3, 6] {
                segment_control(leds, i + offset, true);
                delay.delay_micros(delay_time);
                segment_control(leds, i + offset, false);
            }
        }
        2 => {
            for i in [1, 3, 4, 5, 7] {
                segment_control(leds, i + offset, true);
                delay.delay_micros(delay_time);
                segment_control(leds, i + offset, false);
            }
        }
        3 => {
            for i in [1, 3, 4, 6, 7] {
                segment_control(leds, i + offset, true);
                delay.delay_micros(delay_time);
                segment_control(leds, i + offset, false);
            }
        }
        4 => {
            for i in [2, 3, 4, 6] {
                segment_control(leds, i + offset, true);
                delay.delay_micros(delay_time);
                segment_control(leds, i + offset, false);
            }
        }
        5 => {
            for i in [1, 2, 4, 6, 7] {
                segment_control(leds, i + offset, true);
                delay.delay_micros(delay_time);
                segment_control(leds, i + offset, false);
            }
        }
        6 => {
            for i in [1, 2, 4, 5, 6, 7] {
                segment_control(leds, i + offset, true);
                delay.delay_micros(delay_time);
                segment_control(leds, i + offset, false);
            }
        }
        7 => {
            for i in [1, 3, 6] {
                segment_control(leds, i + offset, true);
                delay.delay_micros(delay_time);
                segment_control(leds, i + offset, false);
            }
        }
        8 => {
            for i in [1, 2, 3, 4, 5, 6, 7] {
                segment_control(leds, i + offset, true);
                delay.delay_micros(delay_time);
                segment_control(leds, i + offset, false);
            }
        }
        9 => {
            for i in [1, 2, 3, 4, 6, 7] {
                segment_control(leds, i + offset, true);
                delay.delay_micros(delay_time);
                segment_control(leds, i + offset, false);
            }
        }
        _ => {}
    }
}

fn segment_control(leds: &mut [Flex; 5], seg: u8, enable: bool) {
    let (on, off) = match seg {
        1 => (1, 2),
        2 => (0, 4),
        3 => (1, 4),
        4 => (2, 4),
        5 => (0, 2),
        6 => (4, 2),
        7 => (3, 1),
        8 => (3, 0),
        9 => (2, 0),
        10 => (0, 1),
        11 => (2, 1),
        12 => (4, 0),
        13 => (4, 1),
        14 => (1, 0),
        _ => (0, 0),
    };
    if enable {
        leds[on].set_high();
        leds[off].set_low();
        leds[on].set_output_enable(true);
        leds[off].set_output_enable(true);
    } else {
        leds[on].set_output_enable(false);
        leds[off].set_output_enable(false);
    }
}
