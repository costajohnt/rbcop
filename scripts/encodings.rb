# Generate src/encodings.bin: Ruby's transcoding of each source encoding a magic comment can name
# to UTF-8 (Parser::Source::Buffer.reencode_string), as RuboCop's Ruby (4.0.6) does it, for
# src/encoding.rs. Every character of each encoding is found by probing String#encode byte by byte.
# An encoding whose conversion is no plain trie of up to three bytes per character gets kind 0
# (UTF8-MAC, CESU-8, the phone carriers' Shift_JIS), GB18030 its four-byte characters as runs.
# usage: ruby scripts/encodings.rb > src/encodings.bin
#
# Format (integers big-endian):
#   u16 alias count; per alias: u8 length, lowercase name, u8 encoding index
#   u8 encoding count; per encoding: u8 length, Encoding#name, u8 kind, then for kinds 1 and 2:
#   u32 entry count; per entry (sorted): u24 key (the bytes; a multibyte one starts above 0x7f),
#   u24 code point (0xFFFFFF: an undefined conversion). ASCII bytes mapping to themselves are left out.
# Kinds: 0 no table (inspected as before: binary, UTF-8, dummy, not tabled), 1 table whose undefined
# conversions read `X from E to UTF-8`, 2 one whose read `X to UTF-8 in conversion from E to UTF-8`,
# 3 no converter (`code converter not found (E to UTF-8)`), 4 GB18030: kind 1's table, then u16 run
# count and per run: u24 first four-byte character (counted from 81308130), u24 code point, u24 length.
# Four-byte characters in no run are undefined conversions.

# String#encode returns an ASCII-only string as it is, so a lone ASCII byte goes through a Converter.
def probe(enc, bytes)
  str = (bytes.pack('C*') + "\n").force_encoding(enc)
  return str.encode('UTF-8') if bytes.any? { |b| b > 0x7f }

  ec = Encoding::Converter.new(enc, Encoding::UTF_8)
  ec.convert(str) + ec.finish
rescue EncodingError => e
  e
end

# [kind, {key => code point}] or nil when Ruby's behaviour is not a plain byte trie of characters.
def table(enc)
  return [3, {}] if probe(enc, [0x80]).is_a?(Encoding::ConverterNotFoundError)

  # ASCII bytes are left out when they map to themselves.

  entries = {}
  kind = nil
  todo = [[]]
  until todo.empty?
    prefix = todo.shift
    256.times do |b|
      seq = prefix + [b]
      r = probe(enc, seq)
      return nil if seq.size == 1 && b < 0x80 && !r.is_a?(String)

      case r
      when String
        chars = r.delete_suffix("\n").codepoints
        return nil unless chars.size == 1

        entries[seq] = chars[0] unless seq == chars && b < 0x80
      when Encoding::UndefinedConversionError
        dump = seq.pack('C*').dump
        k = [nil, "#{dump} from #{enc.name} to UTF-8", "#{dump} to UTF-8 in conversion from #{enc.name} to UTF-8"]
            .index(r.message)
        return nil unless k
        return nil if kind && kind != k

        kind = k
        entries[seq] = 0xFFFFFFFF
      when Encoding::InvalidByteSequenceError
        eb = r.error_bytes.bytes
        ra = r.readagain_bytes.to_s.bytes
        if enc == Encoding::GB18030 && seq.size == 2 && (0x30..0x39).cover?(b) && eb == seq
          next # a four-byte character (four_byte_runs)
        elsif eb == seq && ra == [0x0a]
          return nil if seq.size >= 3

          todo << seq
        elsif !(eb == prefix && ra == [b]) && !(prefix.empty? && eb == [b] && ra.empty?)
          return nil
        end
      else
        return nil
      end
    end
  end
  [kind || 1, entries]
end

def four_byte_runs
  (0...126 * 10 * 126 * 10).each_with_object([]) do |i, runs|
    seq = [0x81 + (i / 12_600), 0x30 + (i / 1260 % 10), 0x81 + (i / 10 % 126), 0x30 + (i % 10)]
    cp = seq.pack('C*').force_encoding(Encoding::GB18030).encode('UTF-8').ord
    if runs.any? && runs[-1][0] + runs[-1][2] == i && runs[-1][1] + runs[-1][2] == cp
      runs[-1][2] += 1
    else
      runs << [i, cp, 1]
    end
  rescue Encoding::UndefinedConversionError
    next
  end
end

out = +''.b
names = Encoding.name_list.map(&:downcase).uniq.sort
encs = []
aliases = []
# Names for the running process's encodings, not for one encoding: UTF-8 here, whatever locale this
# script runs under (docs/known-gaps.md).
PROCESS = %w[external filesystem locale].freeze
names.each do |n|
  e = PROCESS.include?(n) ? Encoding::UTF_8 : Encoding.find(n)
  next unless e

  encs << e unless encs.include?(e)
  aliases << [n, encs.index(e)]
end
out << [aliases.size].pack('n')
aliases.each { |n, i| out << [n.bytesize].pack('C') << n << [i].pack('C') }
out << [encs.size].pack('C')
encs.each do |e|
  t = nil
  t = table(e) if e.ascii_compatible? && !e.dummy? && ![Encoding::UTF_8, Encoding::BINARY].include?(e)
  kind, entries = t || [0, {}]
  kind = 4 if e == Encoding::GB18030
  out << [e.name.bytesize].pack('C') << e.name << [kind].pack('C')
  warn "#{e.name}: kind #{kind}, #{entries.size} entries"
  next unless [1, 2, 4].include?(kind)

  keys = entries.map { |seq, cp| [seq.inject(0) { |a, b| (a << 8) | b }, cp & 0xFFFFFF] }.sort
  out << [keys.size].pack('N')
  keys.each { |k, cp| out << [k, cp].pack('NN').bytes.values_at(1, 2, 3, 5, 6, 7).pack('C*') }
  next unless kind == 4

  runs = four_byte_runs
  out << [runs.size].pack('n')
  runs.each { |run| run.each { |n| out << [n].pack('N')[1..] } }
end
$stdout.binmode
$stdout.write(out)
