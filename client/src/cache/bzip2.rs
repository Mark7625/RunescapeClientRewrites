const BZ_MAX_ALPHA_SIZE: usize = 258;
const BZ_N_GROUPS: usize = 6;
const BZ_G_SIZE: i32 = 50;
const BZ_MAX_SELECTORS: usize = 18002;

pub struct BZip2DecompressionState {
    tt: Vec<i32>,

    n_in_use: i32,
    in_use: [bool; 256],
    in_use_16: [bool; 16],
    seq_to_unseq: [u8; 256],

    state_out_len: i32,
    block_randomised: bool,
    state_out_ch: u8,

    bs_buff: i32,
    bs_live: i32,

    block_size_100k: i32,

    orig_ptr: i32,
    t_pos: i32,
    k0: u8,
    n_block_used: i32,
    unzftab: [i32; 256],
    cftab: [i32; 257],

    mtfa: [u8; 4096],
    mtfbase: [i32; 16],
    selector: [u8; BZ_MAX_SELECTORS],
    selector_mtf: [u8; BZ_MAX_SELECTORS],
    len: [[u8; BZ_MAX_ALPHA_SIZE]; BZ_N_GROUPS],

    min_lens: [i32; BZ_N_GROUPS],
    limit: [[i32; BZ_MAX_ALPHA_SIZE]; BZ_N_GROUPS],
    base: [[i32; BZ_MAX_ALPHA_SIZE]; BZ_N_GROUPS],
    perm: [[i32; BZ_MAX_ALPHA_SIZE]; BZ_N_GROUPS],

    n_block: i32,
    next_in: usize,
    available_in: i32,
    next_out: usize,
    avail_out: i32,
}

impl BZip2DecompressionState {
    pub fn new() -> Self {
        BZip2DecompressionState {
            tt: vec![0; 100_000],
            n_in_use: 0,
            in_use: [false; 256],
            in_use_16: [false; 16],
            seq_to_unseq: [0; 256],
            state_out_len: 0,
            block_randomised: false,
            state_out_ch: 0,
            bs_buff: 0,
            bs_live: 0,
            block_size_100k: 1,
            orig_ptr: 0,
            t_pos: 0,
            k0: 0,
            n_block_used: 0,
            unzftab: [0; 256],
            cftab: [0; 257],
            mtfa: [0; 4096],
            mtfbase: [0; 16],
            selector: [0; BZ_MAX_SELECTORS],
            selector_mtf: [0; BZ_MAX_SELECTORS],
            len: [[0; BZ_MAX_ALPHA_SIZE]; BZ_N_GROUPS],
            min_lens: [0; BZ_N_GROUPS],
            limit: [[0; BZ_MAX_ALPHA_SIZE]; BZ_N_GROUPS],
            base: [[0; BZ_MAX_ALPHA_SIZE]; BZ_N_GROUPS],
            perm: [[0; BZ_MAX_ALPHA_SIZE]; BZ_N_GROUPS],
            n_block: 0,
            next_in: 0,
            available_in: 0,
            next_out: 0,
            avail_out: 0,
        }
    }
}

fn create_decode_tables(
    limit: &mut [i32],
    base: &mut [i32],
    perm: &mut [i32],
    len: &[u8],
    min_len: i32,
    max_len: i32,
    alpha_size: i32,
) {
    let mut pp = 0usize;
    for i in min_len..=max_len {
        for j in 0..alpha_size {
            if len[j as usize] as i32 == i {
                perm[pp] = j;
                pp += 1;
            }
        }
    }

    for i in 0..23 {
        base[i] = 0;
    }

    for i in 0..alpha_size {
        base[len[i as usize] as usize + 1] += 1;
    }

    for i in 1..23 {
        base[i] += base[i - 1];
    }

    for i in 0..23 {
        limit[i] = 0;
    }

    let mut vec = 0i32;
    for i in min_len..=max_len {
        vec += base[(i + 1) as usize] - base[i as usize];
        limit[i as usize] = vec - 1;
        vec <<= 1;
    }

    for i in (min_len + 1)..=max_len {
        base[i as usize] = ((limit[(i - 1) as usize] + 1) << 1) - base[i as usize];
    }
}

fn make_maps(block: &mut BZip2DecompressionState) {
    block.n_in_use = 0;
    for i in 0..256 {
        if block.in_use[i] {
            block.seq_to_unseq[block.n_in_use as usize] = i as u8;
            block.n_in_use += 1;
        }
    }
}

pub fn decompress(
    output: &mut [u8],
    ret_val: i32,
    bz_stream: &[u8],
    max_len: i32,
    min_len: i32,
) -> i32 {
    let mut state = BZip2DecompressionState::new();
    decompress_with_state(&mut state, output, ret_val, bz_stream, max_len, min_len)
}

pub fn decompress_with_state(
    state: &mut BZip2DecompressionState,
    output: &mut [u8],
    ret_val: i32,
    bz_stream: &[u8],
    max_len: i32,
    min_len: i32,
) -> i32 {
    state.next_in = min_len as usize;
    state.next_out = 0;
    state.available_in = max_len;
    state.avail_out = ret_val;
    state.bs_live = 0;
    state.bs_buff = 0;

    decompress_block(state, bz_stream, output);

    ret_val - state.avail_out
}

fn decompress_block(block: &mut BZip2DecompressionState, stream: &[u8], out_buf: &mut [u8]) {
    let mut g_min_len: i32 = 0;
    let mut g_limit: [i32; BZ_MAX_ALPHA_SIZE] = [0; BZ_MAX_ALPHA_SIZE];
    let mut g_base: [i32; BZ_MAX_ALPHA_SIZE] = [0; BZ_MAX_ALPHA_SIZE];
    let mut g_perm: [i32; BZ_MAX_ALPHA_SIZE] = [0; BZ_MAX_ALPHA_SIZE];

    macro_rules! get_bits {
        ($n:expr) => {{
            let num_bits = $n;
            loop {
                if block.bs_live >= num_bits {
                    let v =
                        (block.bs_buff >> (block.bs_live - num_bits)) & ((1i32 << num_bits) - 1);
                    block.bs_live -= num_bits;
                    break v;
                }
                block.bs_buff = (block.bs_buff << 8) | (stream[block.next_in] as i32 & 0xff);
                block.bs_live += 8;
                block.next_in += 1;
                block.available_in -= 1;
            }
        }};
    }
    macro_rules! get_bit {
        () => {
            get_bits!(1)
        };
    }
    macro_rules! get_u_char {
        () => {
            get_bits!(8)
        };
    }

    loop {
        let uc = get_u_char!();
        if uc == 23 {
            return;
        }
        get_u_char!();
        get_u_char!();
        get_u_char!();
        get_u_char!();
        get_u_char!();
        get_u_char!();
        get_u_char!();
        get_u_char!();
        get_u_char!();
        let mut uc = get_bit!();
        block.block_randomised = uc != 0;
        if block.block_randomised {
            println!("PANIC! RANDOMISED BLOCK!");
        }
        block.orig_ptr = 0;
        uc = get_u_char!();
        block.orig_ptr = (block.orig_ptr << 8) | (uc & 0xff);
        uc = get_u_char!();
        block.orig_ptr = (block.orig_ptr << 8) | (uc & 0xff);
        uc = get_u_char!();
        block.orig_ptr = (block.orig_ptr << 8) | (uc & 0xff);

        /*--- Receive the mapping table ---*/

        for i in 0..16 {
            let bit = get_bit!();
            block.in_use_16[i] = bit == 1;
        }

        for i in 0..256 {
            block.in_use[i] = false;
        }

        for i in 0..16 {
            if block.in_use_16[i] {
                for j in 0..16 {
                    let bit = get_bit!();
                    if bit == 1 {
                        block.in_use[i * 16 + j] = true;
                    }
                }
            }
        }

        make_maps(block);
        let alpha_size = block.n_in_use + 2;

        let n_groups = get_bits!(3);
        let n_selectors = get_bits!(15);

        /*--- Now the selectors ---*/
        for i in 0..n_selectors {
            let mut count = 0;
            loop {
                let terminator = get_bit!();
                if terminator == 0 {
                    break;
                }
                count += 1;
            }
            block.selector_mtf[i as usize] = count as u8;
        }

        /*--- Undo the MTF values for the selectors. ---*/

        let mut pos = [0u8; 6];
        for v in 0..n_groups {
            pos[v as usize] = v as u8;
        }

        for i in 0..n_selectors {
            let mut v = block.selector_mtf[i as usize];
            let tmp = pos[v as usize];
            while v > 0 {
                pos[v as usize] = pos[(v - 1) as usize];
                v -= 1;
            }
            pos[0] = tmp;
            block.selector[i as usize] = tmp;
        }

        /*--- Now the coding tables ---*/

        for t in 0..n_groups {
            let mut curr = get_bits!(5);
            for i in 0..alpha_size {
                loop {
                    let mut bit = get_bit!();
                    if bit == 0 {
                        break;
                    }
                    bit = get_bit!();
                    if bit == 0 {
                        curr += 1;
                    } else {
                        curr -= 1;
                    }
                }
                block.len[t as usize][i as usize] = curr as u8;
            }
        }

        /*--- Create the Huffman decoding tables ---*/

        for t in 0..n_groups {
            let mut min_len: i32 = 32;
            let mut max_len: i32 = 0;
            for i in 0..alpha_size {
                let l = block.len[t as usize][i as usize] as i32;
                if l > max_len {
                    max_len = l;
                }
                if l < min_len {
                    min_len = l;
                }
            }

            create_decode_tables(
                &mut block.limit[t as usize],
                &mut block.base[t as usize],
                &mut block.perm[t as usize],
                &block.len[t as usize],
                min_len,
                max_len,
                alpha_size,
            );
            block.min_lens[t as usize] = min_len;
        }

        /*--- Now the MTF values ---*/

        let eob = block.n_in_use + 1; // End of block?
        let mut group_no: i32 = -1;
        let mut group_pos: i32 = 0;
        for i in 0..=255 {
            block.unzftab[i] = 0;
        }

        /*-- MTF init --*/

        let mut kk: i32 = 4095;
        for ii in (0..16).rev() {
            for jj in (0..16).rev() {
                block.mtfa[kk as usize] = (ii * 16 + jj) as u8;
                kk -= 1;
            }
            block.mtfbase[ii as usize] = kk + 1;
        }

        /*-- end MTF init --*/

        let mut nblock: i32 = 0;

        if group_pos == 0 {
            group_no += 1;
            group_pos = BZ_G_SIZE;
            let g_sel = block.selector[group_no as usize];
            g_min_len = block.min_lens[g_sel as usize];
            g_limit = block.limit[g_sel as usize];
            g_perm = block.perm[g_sel as usize];
            g_base = block.base[g_sel as usize];
        }
        group_pos -= 1;
        let mut zn = g_min_len;
        let mut zvec = get_bits!(zn);
        while zvec > g_limit[zn as usize] {
            zn += 1;
            let zj = get_bit!();
            zvec = (zvec << 1) | zj;
        }
        let mut next_sym = g_perm[(zvec - g_base[zn as usize]) as usize];

        while next_sym != eob {
            if next_sym == 0 || next_sym == 1 {
                let mut es: i32 = -1;
                let mut n: i32 = 1;
                loop {
                    if next_sym == 0 {
                        es += n;
                    } else if next_sym == 1 {
                        es += 2 * n;
                    }
                    n *= 2;
                    if group_pos == 0 {
                        group_no += 1;
                        group_pos = BZ_G_SIZE;
                        let g_sel = block.selector[group_no as usize];
                        g_min_len = block.min_lens[g_sel as usize];
                        g_limit = block.limit[g_sel as usize];
                        g_perm = block.perm[g_sel as usize];
                        g_base = block.base[g_sel as usize];
                    }
                    group_pos -= 1;
                    let mut zn_ = g_min_len;
                    let mut zvec_ = get_bits!(zn_);
                    while zvec_ > g_limit[zn_ as usize] {
                        zn_ += 1;
                        let byte10 = get_bit!();
                        zvec_ = (zvec_ << 1) | byte10;
                    }
                    next_sym = g_perm[(zvec_ - g_base[zn_ as usize]) as usize];
                    if !(next_sym == 0 || next_sym == 1) {
                        break;
                    }
                }
                es += 1;
                let uc_ = block.seq_to_unseq[block.mtfa[block.mtfbase[0] as usize] as usize];
                block.unzftab[uc_ as usize] += es;
                for _ in 0..es {
                    block.tt[nblock as usize] = uc_ as i32;
                    nblock += 1;
                }
            } else {
                let mut nn = next_sym - 1;
                let uc_: u8;
                if nn < 16 {
                    let pp = block.mtfbase[0];
                    uc_ = block.mtfa[(pp + nn) as usize];
                    while nn > 3 {
                        let z = pp + nn;
                        block.mtfa[z as usize] = block.mtfa[(z - 1) as usize];
                        block.mtfa[(z - 1) as usize] = block.mtfa[(z - 2) as usize];
                        block.mtfa[(z - 2) as usize] = block.mtfa[(z - 3) as usize];
                        block.mtfa[(z - 3) as usize] = block.mtfa[(z - 4) as usize];
                        nn -= 4;
                    }
                    while nn > 0 {
                        block.mtfa[(pp + nn) as usize] = block.mtfa[(pp + nn - 1) as usize];
                        nn -= 1;
                    }
                    block.mtfa[pp as usize] = uc_;
                } else {
                    /* general case */
                    let lno = nn / 16; // 16 is the MTFL size
                    let off = nn % 16;
                    let mut pp = block.mtfbase[lno as usize] + off;
                    uc_ = block.mtfa[pp as usize];
                    while pp > block.mtfbase[lno as usize] {
                        block.mtfa[pp as usize] = block.mtfa[(pp - 1) as usize];
                        pp -= 1;
                    }
                    block.mtfbase[lno as usize] += 1;
                    let mut lno_ = lno;
                    while lno_ > 0 {
                        block.mtfbase[lno_ as usize] -= 1;
                        block.mtfa[block.mtfbase[lno_ as usize] as usize] =
                            block.mtfa[(block.mtfbase[(lno_ - 1) as usize] + 16 - 1) as usize];
                        lno_ -= 1;
                    }
                    block.mtfbase[0] -= 1;
                    block.mtfa[block.mtfbase[0] as usize] = uc_;
                    if block.mtfbase[0] == 0 {
                        let mut kk_: i32 = 4095;
                        for ii in (0..16).rev() {
                            for jj in (0..16).rev() {
                                block.mtfa[kk_ as usize] =
                                    block.mtfa[(block.mtfbase[ii as usize] + jj) as usize];
                                kk_ -= 1;
                            }
                            block.mtfbase[ii as usize] = kk_ + 1;
                        }
                    }
                }

                block.unzftab[block.seq_to_unseq[uc_ as usize] as usize] += 1;
                block.tt[nblock as usize] = block.seq_to_unseq[uc_ as usize] as i32;
                nblock += 1;
                if group_pos == 0 {
                    group_no += 1;
                    group_pos = BZ_G_SIZE;
                    let byte14 = block.selector[group_no as usize];
                    g_min_len = block.min_lens[byte14 as usize];
                    g_limit = block.limit[byte14 as usize];
                    g_perm = block.perm[byte14 as usize];
                    g_base = block.base[byte14 as usize];
                }
                group_pos -= 1;
                let mut zn_ = g_min_len;
                let mut zvec_ = get_bits!(zn_);
                while zvec_ > g_limit[zn_ as usize] {
                    zn_ += 1;
                    let byte11 = get_bit!();
                    zvec_ = (zvec_ << 1) | byte11;
                }
                next_sym = g_perm[(zvec_ - g_base[zn_ as usize]) as usize];
            }
        }

        /*
         * Now we know what nblock is, we can do a better sanity check on
         * s->origPtr.
         */
        block.state_out_len = 0;
        block.state_out_ch = 0;
        /*-- Set up cftab to facilitate generation of T^(-1) --*/
        block.cftab[0] = 0;
        for i in 0..256 {
            block.cftab[i + 1] = block.unzftab[i];
        }

        for i in 1..=256 {
            block.cftab[i] += block.cftab[i - 1];
        }

        /*-- compute the T^(-1) vector --*/
        for i in 0..nblock {
            let uc_ = (block.tt[i as usize] & 0xff) as u8;
            block.tt[block.cftab[uc_ as usize] as usize] |= i << 8;
            block.cftab[uc_ as usize] += 1;
        }

        block.t_pos = block.tt[block.orig_ptr as usize] >> 8;
        block.n_block_used = 0;
        block.t_pos = block.tt[block.t_pos as usize];
        block.k0 = (block.t_pos & 0xff) as u8;
        block.t_pos >>= 8;
        block.n_block_used += 1;
        block.n_block = nblock;
        un_rle_obuf_to_output_fast(block, out_buf);
        if !(block.n_block_used == block.n_block + 1 && block.state_out_len == 0) {
            return;
        }
    }
}

fn un_rle_obuf_to_output_fast(block: &mut BZip2DecompressionState, buf: &mut [u8]) {
    let mut state_out_ch = block.state_out_ch;
    let mut state_out_len = block.state_out_len;
    let mut n_block_used = block.n_block_used;
    let mut k0 = block.k0;
    let mut t_pos = block.t_pos;
    let mut cs_next_out = block.next_out;
    let mut cs_avail_out = block.avail_out;

    let saved_n_block_pp = block.n_block + 1;

    'outer: loop {
        /* try to finish existing run */
        if state_out_len > 0 {
            loop {
                if cs_avail_out == 0 {
                    break 'outer;
                }
                if state_out_len == 1 {
                    break;
                }
                buf[cs_next_out] = state_out_ch;
                /*
                 * In the actual implementation it updates the BZ CRC here,
                 * but JaGex doesn't do this.
                 */
                state_out_len -= 1;
                cs_next_out += 1;
                cs_avail_out -= 1;
            }
            if cs_avail_out == 0 {
                state_out_len = 1;
                break 'outer;
            }
            buf[cs_next_out] = state_out_ch;
            cs_next_out += 1;
            cs_avail_out -= 1;
        }

        loop {
            if n_block_used == saved_n_block_pp {
                state_out_len = 0;
                break 'outer;
            }
            state_out_ch = k0;

            // BZ_GET_FAST_C
            t_pos = block.tt[t_pos as usize];
            let k1 = (t_pos & 0xff) as u8;
            t_pos >>= 8;

            n_block_used += 1;
            if k1 != k0 {
                k0 = k1;
                if cs_avail_out == 0 {
                    state_out_len = 1;
                } else {
                    buf[cs_next_out] = state_out_ch;
                    cs_next_out += 1;
                    cs_avail_out -= 1;
                    continue;
                }
                break 'outer;
            }
            if n_block_used != saved_n_block_pp {
                break;
            }
            if cs_avail_out == 0 {
                state_out_len = 1;
                break 'outer;
            }
            buf[cs_next_out] = state_out_ch;
            cs_next_out += 1;
            cs_avail_out -= 1;
            continue;
        }

        state_out_len = 2;

        // BZ_GET_FAST_C
        t_pos = block.tt[t_pos as usize];
        let k1 = (t_pos & 0xff) as u8;
        t_pos >>= 8;
        // end BZ_GET_FAST_C

        n_block_used += 1;
        if n_block_used != saved_n_block_pp {
            if k1 != k0 {
                k0 = k1;
            } else {
                state_out_len = 3;

                t_pos = block.tt[t_pos as usize];
                let k1_ = (t_pos & 0xff) as u8;
                t_pos >>= 8;

                n_block_used += 1;
                if n_block_used != saved_n_block_pp {
                    if k1_ != k0 {
                        k0 = k1_;
                    } else {
                        t_pos = block.tt[t_pos as usize];
                        let k1__ = (t_pos & 0xff) as u8;
                        t_pos >>= 8;

                        n_block_used += 1;
                        state_out_len = k1__ as i32 + 4;

                        t_pos = block.tt[t_pos as usize];
                        k0 = (t_pos & 0xff) as u8;
                        t_pos >>= 8;

                        n_block_used += 1;
                    }
                }
            }
        }
    }

    block.state_out_ch = state_out_ch;
    block.state_out_len = state_out_len;
    block.n_block_used = n_block_used;
    block.k0 = k0;
    block.t_pos = t_pos;
    block.next_out = cs_next_out;
    block.avail_out = cs_avail_out;
}
