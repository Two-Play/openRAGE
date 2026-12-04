//! The opcodes of GTA VI scripts: a name and the operands of each, by number.
//!
//! Operands: `b` u8, `B` i8, `w` u16, `d` u32, `q` u64, `f` f32, `h` u32 shown in hex,
//! `n` a byte of two numbers (its high and its low four bits),
//! `j`/`J` a jump of 8/32 bits (from where the operand starts), `s` a script the
//! script builds on (0: itself), `o`/`O` a code offset of 32/16 bits, `x` a byte
//! whose meaning is not known. An empty name: the opcode is not understood, not
//! even its length. Names `op_N` have a known length only. Five opcodes a row;
//! the number behind a row is that of its first.

#[rustfmt::skip]
pub(super) static OPS: [(&str, &str); 545] = [
    ("nop", ""), ("arg_get", "b"), ("arg_get_0", ""), ("arg_get_1", ""), ("arg_get_2", ""), // 0
    ("arg_get_3", ""), ("arg_get_4", ""), ("arg_get_n", "bb"), ("arg_get_wide", "bb"), ("arg_set", "b"), // 5
    ("arg_set_n", "bb"), ("arg_addr", "b"), ("local_get", "b"), ("local_get_0", ""), ("local_get_1", ""), // 10
    ("local_get_2", ""), ("local_get_3", ""), ("local_get_4", ""), ("local_get_5", ""), ("local_get_6", ""), // 15
    ("local_get_n", "bb"), ("local_get_wide", "bb"), ("local_addr", "b"), ("local_set", "b"), ("local_set_0", ""), // 20
    ("local_set_1", ""), ("local_set_2", ""), ("local_set_3", ""), ("local_set_4", ""), ("local_set_5", ""), // 25
    ("local_set_6", ""), ("local_set_n", "bb"), ("local_put", "b"), ("push_0", ""), ("push_1", ""), // 30
    ("push_2", ""), ("push_3", ""), ("push_4", ""), ("push_5", ""), ("push_6", ""), // 35
    ("push_7", ""), ("push_8", ""), ("push_9", ""), ("push_m1", ""), ("push_f1", ""), // 40
    ("push_u8", "b"), ("push_i32", "d"), ("push_f32", "f"), ("push_i64", "q"), ("push_u8x4", "bbbb"), // 45
    ("push_i32x4", "dddd"), ("push_bit", "b"), ("push_data", "d"), ("dup", ""), ("dup_n", "b"), // 50
    ("pick", "B"), ("obj_get_s8", "b"), ("obj_get_u8", "b"), ("obj_get_s16", "b"), ("obj_get_u16", "b"), // 55
    ("obj_get_i32", "b"), ("this_get_i32", "b"), ("obj_get_i64", "b"), ("this_get_i64", "b"), ("obj_get_n", "bb"), // 60
    ("obj_addr", "b"), ("ext_get_s8", "b"), ("ext_get_u8", "b"), ("ext_get_s16", "b"), ("ext_get_u16", "b"), // 65
    ("ext_get_i32", "b"), ("ext_get_i64", "b"), ("ext_get_n", "bb"), ("stk_get_s8", "bb"), ("stk_get_u8", "bb"), // 70
    ("stk_get_s16", "bb"), ("stk_get_u16", "bb"), ("stk_get_i32", "bb"), ("stk_get_i64", "bb"), ("stk_get_n", "bbb"), // 75
    ("ptr_get_s8", "b"), ("ptr_get_u8", "b"), ("ptr_get_s16", "b"), ("ptr_get_u16", "b"), ("ptr_get_i32", "b"), // 80
    ("this_raw_get_i32", "b"), ("ptr_get_i64", "b"), ("this_raw_get_i64", "b"), ("ptr_get_n", "bb"), ("ptr_add", "b"), // 85
    ("global_get_s8", "bb"), ("global_get_u8", "bb"), ("global_get_s16", "bb"), ("global_get_u16", "bb"), ("global_get_i32", "bb"), // 90
    ("global_get_i64", "bb"), ("global_get_n", "bbb"), ("global_addr", "bb"), ("op_98", "x"), ("obj_set_u8", "b"), // 95
    ("obj_set_u16", "b"), ("obj_set_i32", "b"), ("obj_set_i64", "b"), ("obj_set_ref", "b"), ("obj_set_n", "bb"), // 100
    ("obj_set_i32_n", "bb"), ("op_106", "xx"), ("ext_set_u8", "b"), ("ext_set_u16", "b"), ("ext_set_i32", "b"), // 105
    ("ext_set_i64", "b"), ("ext_set_ref", "b"), ("ext_set_n", "bb"), ("ptr_set_u8", "b"), ("ptr_set_u16", "b"), // 110
    ("ptr_set_i32", "b"), ("ptr_set_i64", "b"), ("ptr_set_ref", "b"), ("ptr_set_n", "bb"), ("ptr_set_i32_n", "bb"), // 115
    ("op_120", "xx"), ("global_set_u8", "bb"), ("global_set_u16", "bb"), ("global_set_i32", "bb"), ("global_set_i64", "bb"), // 120
    ("global_set_n", "bbb"), ("op_126", "xxxxx"), ("op_127", "xxxxx"), ("drop", ""), ("drop_n", "b"), // 125
    ("nip_n", "b"), ("enter", "n"), ("enter_aligned", "nb"), ("call", "so"), ("call", "sO"), // 130
    ("call_method", "bdb"), ("call_method", "bwb"), ("call_method", "bbb"), ("op_138", "xx"), ("call_native", "hbb"), // 135
    ("op_140", "xxxx"), ("op_141", "xxxxx"), ("op_142", "xx"), ("op_143", "x"), ("ret", ""), // 140
    ("ret_value", ""), ("ret_n", "b"), ("op_147", "x"), ("op_148", ""), ("op_149", "x"), // 145
    ("op_150", "d"), ("new", "db"), ("op_152", ""), ("op_153", "d"), ("array_get_i64", ""), // 150
    ("array_addr", ""), ("jmp", "J"), ("jmp", "j"), ("switch", "dd"), ("jz", "J"), // 155
    ("jz", "j"), ("jz_i64", "J"), ("jnz", "J"), ("jnz", "j"), ("jnz_i64", "J"), // 160
    ("jeq_i32", "J"), ("jeq_i64", "J"), ("jeq_f32", "J"), ("jeq_f64", "J"), ("jne_i32", "J"), // 165
    ("jne_i64", "J"), ("jne_f32", "J"), ("jne_f64", "J"), ("jgt_i32", "J"), ("jgt_u32", "J"), // 170
    ("jgt_i64", "J"), ("jgt_u64", "J"), ("jgt_f32", "J"), ("jgt_f64", "J"), ("jge_i32", "J"), // 175
    ("jge_u32", "J"), ("jge_i64", "J"), ("jge_u64", "J"), ("jge_f32", "J"), ("jge_f64", "J"), // 180
    ("jlt_i32", "J"), ("jlt_u32", "J"), ("jlt_i64", "J"), ("jlt_u64", "J"), ("jlt_f32", "J"), // 185
    ("jlt_f64", "J"), ("jle_i32", "J"), ("jle_u32", "J"), ("jle_i64", "J"), ("jle_u64", "J"), // 190
    ("jle_f32", "J"), ("jle_f64", "J"), ("not_i32", ""), ("not_i64", ""), ("bool_i32", ""), // 195
    ("bool_i64", ""), ("eq_i32", ""), ("eq_i64", ""), ("eq_f32", ""), ("eq_f64", ""), // 200
    ("gt_i32", ""), ("gt_u32", ""), ("gt_i64", ""), ("gt_u64", ""), ("gt_f32", ""), // 205
    ("gt_f64", ""), ("lt_i32", ""), ("lt_u32", ""), ("lt_i64", ""), ("lt_u64", ""), // 210
    ("lt_f32", ""), ("lt_f64", ""), ("ne_i32", ""), ("ne_i64", ""), ("ne_f32", ""), // 215
    ("ne_f64", ""), ("ge_i32", ""), ("ge_u32", ""), ("ge_i64", ""), ("ge_u64", ""), // 220
    ("ge_f32", ""), ("ge_f64", ""), ("le_i32", ""), ("le_u32", ""), ("le_i64", ""), // 225
    ("le_u64", ""), ("le_f32", ""), ("le_f64", ""), ("select", ""), ("select_u8", "bb"), // 230
    ("select_i32", "dd"), ("select_i64", "qq"), ("load_s8", ""), ("load_u8", ""), ("load_s16", ""), // 235
    ("load_u16", ""), ("load_i32", ""), ("load_i64", ""), ("load_n", "w"), ("store_u8", ""), // 240
    ("store_u16", ""), ("store_i32", ""), ("store_i64", ""), ("store_ref", ""), ("load_at", "b"), // 245
    ("add_i32", ""), ("add_i64", ""), ("add_f32", ""), ("add_f64", ""), ("sub_i32", ""), // 250
    ("sub_i64", ""), ("sub_f32", ""), ("sub_f64", ""), ("inc_i32", ""), ("arg_inc", "b"), // 255
    ("local_inc", "b"), ("obj_inc", "b"), ("ptr_inc", "b"), ("arg_postinc", "b"), ("local_postinc", "b"), // 260
    ("dec_i32", ""), ("arg_dec", "b"), ("local_dec", "b"), ("obj_dec", "b"), ("ptr_dec", "b"), // 265
    ("arg_postdec", "b"), ("local_postdec", "b"), ("mul_i32", ""), ("mul_i64", ""), ("mul_f32", ""), // 270
    ("mul_f64", ""), ("div_i32", ""), ("div_u32", ""), ("div_i64", ""), ("div_u64", ""), // 275
    ("div_f32", ""), ("div_f64", ""), ("mod_i32", ""), ("mod_u32", ""), ("mod_i64", ""), // 280
    ("mod_u64", ""), ("mod_f32", ""), ("mod_f64", ""), ("and_i32", ""), ("and_i64", ""), // 285
    ("or_i32", ""), ("or_i64", ""), ("xor_i32", ""), ("xor_i64", ""), ("bnot_i32", ""), // 290
    ("bnot_i64", ""), ("shl_i32", ""), ("shl_i64", ""), ("sar_i32", ""), ("shr_u32", ""), // 295
    ("sar_i64", ""), ("shr_u64", ""), ("neg_i32", ""), ("neg_i64", ""), ("neg_f32", ""), // 300
    ("neg_f64", ""), ("abs_i32", ""), ("abs_i64", ""), ("abs_f32", ""), ("sqrt_f32", ""), // 305
    ("sqr_f32", ""), ("pow_i32", ""), ("pow_i64", ""), ("op_313", ""), ("op_314", ""), // 310
    ("op_315", ""), ("op_316", ""), ("op_317", ""), ("op_318", ""), ("op_319", ""), // 315
    ("op_320", ""), ("max_i32", ""), ("max_u32", ""), ("max_i64", ""), ("max_u64", ""), // 320
    ("max_f32", ""), ("min_i32", ""), ("min_u32", ""), ("min_i64", ""), ("min_u64", ""), // 325
    ("min_f32", ""), ("round_f32", ""), ("floor_f32", ""), ("ceil_f32", ""), ("clamp_i32", ""), // 330
    ("clamp_u32", ""), ("clamp_f32", ""), ("lerp_f32", ""), ("sign_i32", ""), ("sign_i64", ""), // 335
    ("sign_f32", ""), ("sext8", ""), ("sext8", ""), ("zext8", ""), ("zext8", ""), // 340
    ("sext16", ""), ("sext16", ""), ("zext16", ""), ("zext16", ""), ("nop_cast", ""), // 345
    ("f32_to_i32", ""), ("f64_to_i32", ""), ("nop_cast", ""), ("i32_to_i64", ""), ("f32_to_i64", ""), // 350
    ("f64_to_i64", ""), ("u32_to_i64", ""), ("i32_to_f32", ""), ("u32_to_f32", ""), ("i64_to_f32", ""), // 355
    ("u64_to_f32", ""), ("f64_to_f32", ""), ("i32_to_f64", ""), ("u32_to_f64", ""), ("i64_to_f64", ""), // 360
    ("u64_to_f64", ""), ("f32_to_f64", ""), ("op_367", "xx"), ("op_368", "xx"), ("op_369", "xx"), // 365
    ("op_370", "x"), ("op_371", "xxxx"), ("op_372", ""), ("op_373", "xx"), ("op_374", "xxxxx"), // 370
    ("op_375", "d"), ("op_376", "x"), ("zero_n", "w"), ("equal_n", "w"), ("op_379", "d"), // 375
    ("op_380", ""), ("array_len", ""), ("array_get_s8", ""), ("array_get_u8", ""), ("array_get_s16", ""), // 380
    ("array_get_u16", ""), ("array_get_i32", ""), ("array_get_n", ""), ("array_set_u8", ""), ("array_set_u16", ""), // 385
    ("array_set_i32", ""), ("op_391", ""), ("op_392", "x"), ("local_get", "w"), ("local_get_n", "ww"), // 390
    ("local_addr", "w"), ("local_set", "w"), ("local_set_n", "ww"), ("enter_wide", "bwb"), ("", ""), // 395
    ("op_400", "xxxxxx"), ("op_401", "xx"), ("op_402", "xxx"), ("obj_get_s8", "w"), ("obj_get_u8", "w"), // 400
    ("obj_get_s16", "w"), ("obj_get_u16", "w"), ("obj_get_i32", "w"), ("obj_get_i64", "w"), ("obj_get_n", "ww"), // 405
    ("obj_addr", "w"), ("stk_get_s8", "ww"), ("stk_get_u8", "ww"), ("stk_get_s16", "ww"), ("stk_get_u16", "ww"), // 410
    ("stk_get_i32", "ww"), ("stk_get_i64", "ww"), ("stk_get_n", "www"), ("ptr_get_s8", "w"), ("ptr_get_u8", "w"), // 415
    ("ptr_get_s16", "w"), ("ptr_get_u16", "w"), ("ptr_get_i32", "w"), ("ptr_get_i64", "w"), ("ptr_get_n", "ww"), // 420
    ("ptr_add", "w"), ("global_get_s8", "bd"), ("global_get_u8", "bd"), ("global_get_s16", "bd"), ("global_get_u16", "bd"), // 425
    ("global_get_i32", "bd"), ("global_get_i64", "bd"), ("global_get_n", "bdw"), ("global_addr", "bd"), ("obj_set_u8", "w"), // 430
    ("obj_set_u16", "w"), ("obj_set_i32", "w"), ("obj_set_i64", "w"), ("obj_set_ref", "w"), ("obj_set_n", "ww"), // 435
    ("ptr_set_u8", "w"), ("ptr_set_u16", "w"), ("ptr_set_i32", "w"), ("ptr_set_i64", "w"), ("ptr_set_ref", "w"), // 440
    ("ptr_set_n", "ww"), ("global_set_u8", "bd"), ("global_set_u16", "bd"), ("global_set_i32", "bd"), ("global_set_i64", "bd"), // 445
    ("global_set_n", "bdw"), ("global_read_s8", "bd"), ("global_read_u8", "bd"), ("global_read_s16", "bd"), ("global_read_u16", "bd"), // 450
    ("global_read_i32", "bd"), ("global_read_i64", "bd"), ("global_read_n", "bdw"), ("global_read_addr", "bd"), ("op_459", "xxxxxxx"), // 455
    ("array_len_i64", ""), ("op_461", "xxxx"), ("op_462", "xxxx"), ("op_463", "xxxx"), ("op_464", "xxxx"), // 460
    ("op_465", "xx"), ("op_466", "xx"), ("op_467", ""), ("op_468", "x"), ("op_469", ""), // 465
    ("op_470", "x"), ("op_471", "x"), ("stack_addr", "b"), ("vec_add", ""), ("vec_sub", ""), // 470
    ("vec_mul", ""), ("vec_div", ""), ("vec_min", ""), ("vec_max", ""), ("vec_clamp", ""), // 475
    ("vec_lerp", ""), ("vec_scale", ""), ("vec_madd", ""), ("vec_dot4", ""), ("vec_normalize4", ""), // 480
    ("vec_splat", ""), ("vec_dot3", ""), ("vec_normalize3", ""), ("vec3_make", ""), ("push_vec3", "fff"), // 485
    ("arg_get_vec", "b"), ("arg_set_vec", "b"), ("local_get_vec", "b"), ("local_set_vec", "b"), ("local_put_vec", "b"), // 490
    ("obj_get_vec", "b"), ("obj_set_vec", "b"), ("ext_get_vec", "b"), ("ext_set_vec", "b"), ("ptr_get_vec", "b"), // 495
    ("ptr_set_vec", "b"), ("global_get_vec", "bd"), ("global_set_vec", "bd"), ("stk_get_vec", "bb"), ("global_read_vec", "bd"), // 500
    ("", ""), ("op_506", ""), ("op_507", "xxxxx"), ("op_508", "xxxxx"), ("op_509", "xxxxxx"), // 505
    ("op_510", "xxxxxx"), ("op_511", "xx"), ("op_512", "xx"), ("op_513", "xx"), ("op_514", "xx"), // 510
    ("op_515", ""), ("op_516", "xxxx"), ("op_517", "xxxxxx"), ("op_518", "xxxxx"), ("op_519", "xxxxx"), // 515
    ("op_520", "xxxx"), ("op_521", ""), ("op_522", "xxxx"), ("op_523", "xxxx"), ("op_524", ""), // 520
    ("op_525", ""), ("op_526", ""), ("op_527", "xxxx"), ("op_528", "xxxx"), ("op_529", "xxxxx"), // 525
    ("", ""), ("", ""), ("", ""), ("", ""), ("", ""), // 530
    ("", ""), ("", ""), ("", ""), ("", ""), ("", ""), // 535
    ("", ""), ("", ""), ("", ""), ("", ""), ("", ""), // 540
];
