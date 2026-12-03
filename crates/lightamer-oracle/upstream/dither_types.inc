typedef enum dt_iop_dither_type_t
{
  DITHER_RANDOM = 0,      // $DESCRIPTION: "random"
  DITHER_FS1BIT = 1,      // $DESCRIPTION: "Floyd-Steinberg 1-bit B&W"
  DITHER_FS1BIT_COLOR = 6,// $DESCRIPTION: "Floyd-Steinberg 1-bit RGB"
  DITHER_FS2BIT_GRAY = 7, // $DESCRIPTION: "Floyd-Steinberg 2-bit gray"
  DITHER_FS2BIT = 8,      // $DESCRIPTION: "Floyd-Steinberg 2-bit RGB"
  DITHER_FS4BIT_GRAY = 2, // $DESCRIPTION: "Floyd-Steinberg 4-bit gray"
  DITHER_FS4BIT = 9,      // $DESCRIPTION: "Floyd-Steinberg 4-bit RGB"
  DITHER_FS6BIT_GRAY = 10, // $DESCRIPTION: "Floyd-Steinberg 6-bit gray"
  DITHER_FS8BIT = 3,      // $DESCRIPTION: "Floyd-Steinberg 8-bit RGB"
  DITHER_FS16BIT = 4,     // $DESCRIPTION: "Floyd-Steinberg 16-bit RGB"
  DITHER_FSAUTO = 5,      // $DESCRIPTION: "Floyd-Steinberg auto"
  POSTER_2 = 0x101,	  // $DESCRIPTION: "posterize 2 levels per channel"
  POSTER_3 = 0x102,	  // $DESCRIPTION: "posterize 3 levels per channel"
  POSTER_4 = 0x103,	  // $DESCRIPTION: "posterize 4 levels per channel"
  POSTER_5 = 0x104,	  // $DESCRIPTION: "posterize 5 levels per channel"
  POSTER_6 = 0x105,	  // $DESCRIPTION: "posterize 6 levels per channel"
  POSTER_7 = 0x106,	  // $DESCRIPTION: "posterize 7 levels per channel"
  POSTER_8 = 0x107,	  // $DESCRIPTION: "posterize 8 levels per channel"
} dt_iop_dither_type_t;
#define POSTERIZE_FLAG 0x100
typedef struct dt_iop_dither_params_t
{
  dt_iop_dither_type_t dither_type; // $DEFAULT: DITHER_FSAUTO $DESCRIPTION: "method"
  int palette; // reserved for future extensions
  struct
  {
    float radius;   // reserved for future extensions
    float range[4]; // reserved for future extensions {0,0,1,1}
    float damping;  // $MIN: -200.0 $MAX: 0.0 $DEFAULT: -100.0 $DESCRIPTION: "damping"
  } random;
} dt_iop_dither_params_t;
typedef struct dt_iop_dither_data_t
{
  dt_iop_dither_type_t dither_type;
  struct
  {
    float radius;
    float range[4];
    float damping;
  } random;
} dt_iop_dither_data_t;
