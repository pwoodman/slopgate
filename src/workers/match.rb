require "json"
d=JSON.parse(ENV.fetch("SG_PATTERN"))
flags=d["flags"].chars.reduce(0){|n,f| n | {"i"=>Regexp::IGNORECASE,"m"=>Regexp::MULTILINE}.fetch(f)}
rx=Regexp.new(d["pattern"],flags)
rows=[]
d["sample"].scan(rx) do
  m=Regexp.last_match
  rows << (0...[12,m.size].min).map{|i| m.begin(i) ? m.offset(i) : nil}
  break if rows.length>=9
end
out={unit:"code points",matches:rows}
out[:replacement]=d["sample"].gsub(rx,d["replacement"]) if d["replacement"] && rows.length<=8
puts JSON.generate(out)
