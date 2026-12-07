import re, sys
indev, outdev = sys.argv[1], sys.argv[2]
p = "host/cfg/reaper.ini"
s = open(p).read()
s = re.sub(r"(?m)^coreaudioindevnew=.*$", "coreaudioindevnew=" + indev, s)
s = re.sub(r"(?m)^coreaudiooutdevnew=.*$", "coreaudiooutdevnew=" + outdev, s)
open(p, "w").write(s)
print("in=%r out=%r" % (indev, outdev))
