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

use core::default;
use core::f32::consts::PI;

use defmt::{error, info, warn};
use esp_hal::clock::CpuClock;
use esp_hal::delay::Delay;
use esp_hal::gpio::{Flex, Output, OutputConfig};
use esp_hal::i2c::master::I2c;
use esp_hal::i2s::master::{Channels, I2s, TdmConfig};
use esp_hal::time::Rate;
use esp_hal::{dma_rx_stream_buffer, dma_tx_buffer, dma_tx_stream_buffer, i2c, main, peripherals};

use micromath::F32Ext;

#[panic_handler]
fn panic(panic_info: &core::panic::PanicInfo) -> ! {
    error!("{}", panic_info);
    loop {}
}

extern crate alloc;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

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

    // 10 sd
    // 11 mc
    // 12 bck
    // 13 din
    // 14 ws

    const X: usize = 1920;
    let freq = 400f32;
    let mut samples = [0i32; X];
    for i in 0..X {
        let a = ((i as f32) / (X as f32) * 2f32 * PI * freq / 25f32).sin() * (i32::MAX as f32);
        // let a = ((i > (X / 2)) as i32 * 2 - 1) * i32::MAX;
        samples[i] = a as i32 >> 4;
    }
    let mut bytes = [0u8; (X * 8)];
    for i in 0..X {
        let val_bytes = samples[i].to_le_bytes();
        bytes[i * 8 + 0] = val_bytes[0];
        bytes[i * 8 + 1] = val_bytes[1];
        bytes[i * 8 + 2] = val_bytes[2];
        bytes[i * 8 + 3] = val_bytes[3];
        bytes[i * 8 + 4] = val_bytes[0];
        bytes[i * 8 + 5] = val_bytes[1];
        bytes[i * 8 + 6] = val_bytes[2];
        bytes[i * 8 + 7] = val_bytes[3];
        info!("{}", bytes[(i * 8)..(i * 8 + 8)]);
    }

    let delay = Delay::new();

    let mut mute = Output::new(
        peripherals.GPIO10,
        esp_hal::gpio::Level::Low,
        Default::default(),
    );

    let i2s = I2s::new(
        peripherals.I2S0,
        peripherals.DMA_CH0,
        TdmConfig::new_tdm_philips()
            .with_sample_rate(Rate::from_khz(48))
            .with_data_format(esp_hal::i2s::master::DataFormat::Data32Channel32)
            .with_channels(Channels::STEREO),
    )
    .unwrap()
    .with_mclk(peripherals.GPIO11);

    let i2s_tx = i2s
        .i2s_tx
        .with_bclk(peripherals.GPIO12)
        .with_ws(peripherals.GPIO14)
        .with_dout(peripherals.GPIO13)
        .build();

    let tx_buffer = dma_tx_stream_buffer!(16 * 64, 64);
    let mut transfer = i2s_tx.write(tx_buffer).unwrap();

    mute.set_high();

    loop {
        let mut written = 0;
        while written < bytes.len() {
            if transfer.available_bytes() > 0 {
                let out_written = transfer.push(&bytes[written..]);
                written += out_written;
            }
        }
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
