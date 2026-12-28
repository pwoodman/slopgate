import java.util.*;
import java.util.regex.*;
class Match {
  public static void main(String[] args) {
    String flags=System.getenv("SG_FLAGS");
    Pattern p=Pattern.compile((flags.isEmpty()?"":"(?"+flags+")")+System.getenv("SG_RX"));
    Matcher m=p.matcher(System.getenv("SG_SAMPLE"));
    List<String> rows=new ArrayList<>();
    while (rows.size()<9 && m.find()) {
      List<String> groups=new ArrayList<>();
      for(int i=0;i<=Math.min(11,m.groupCount());i++)
        groups.add(m.start(i)<0 ? "null" : "["+m.start(i)+","+m.end(i)+"]");
      rows.add(groups.toString());
    }
    String replace=System.getenv("SG_REPLACE");
    if (replace != null && rows.size() <= 8) {
      String value=m.replaceAll(replace);
      if (value.length()>65536) throw new IllegalArgumentException();
      try {
        java.nio.file.Files.writeString(java.nio.file.Path.of("replacement.txt"),value);
      } catch (java.io.IOException ex) {throw new IllegalStateException(ex);}
    }
    System.out.print("{\"unit\":\"UTF-16 code units\",\"matches\":"+rows+"}");
  }
}
