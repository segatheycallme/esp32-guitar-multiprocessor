#include <driver/i2s.h>

#define I2S_MCLK  18   // Connects to PCM1808 SCK
#define I2S_BCK   15  // Connects to PCM1808 BCK
#define I2S_LRC   17  // Connects to PCM1808 LRC
#define I2S_DIN   16  // Connects to PCM1808 OUT

#define SAMPLE_RATE 48000

  int32_t count2 = 0;
void setup() {
  Serial.begin(115200);

  i2s_config_t i2s_config = {
    .mode = (i2s_mode_t)(I2S_MODE_MASTER | I2S_MODE_RX),
    .sample_rate = SAMPLE_RATE,
    .bits_per_sample = I2S_BITS_PER_SAMPLE_32BIT, // PCM1808 outputs 24-bit in 32-bit frames
    .channel_format = I2S_CHANNEL_FMT_RIGHT_LEFT,
    .communication_format = I2S_COMM_FORMAT_STAND_I2S,
    .intr_alloc_flags = ESP_INTR_FLAG_LEVEL1,
    .dma_buf_count = 4,
    .dma_buf_len = 256,
    .use_apll = true,              // Use APLL for accurate audio clocks
    .tx_desc_auto_clear = false,
    .fixed_mclk = SAMPLE_RATE * 256 // 12.288 MHz for 48 kHz
  };

  i2s_pin_config_t pin_config = {
    .mck_io_num = I2S_MCLK,
    .bck_io_num = I2S_BCK,
    .ws_io_num = I2S_LRC,
    .data_out_num = I2S_PIN_NO_CHANGE,
    .data_in_num = I2S_DIN
  };

  i2s_driver_install(I2S_NUM_0, &i2s_config, 0, NULL);
  i2s_set_pin(I2S_NUM_0, &pin_config);
  Serial.printf("finished");

}

void loop() {
  int32_t samples[64];
  size_t bytes_read = 0;

  i2s_read(I2S_NUM_0, samples, sizeof(samples), &bytes_read, portMAX_DELAY);

  // Print the first Left and Right samples (shifted right by 8 to get 24-bit signed values)
  int32_t left  = samples[0] >> 8;
  int32_t right = samples[1] >> 8;
  if (count2 > 100) {

    count2 = 0;
  Serial.printf("L:%d\t", left);
  }
  count2++;
}
