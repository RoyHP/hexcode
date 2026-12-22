#!/usr/bin/perl
# A stand-in for the agent's `attach` in the tests of `link`: a session
# that is always there, and says back what is typed. Sent `{N}`, it prints
# N bytes, no further than it is let go, as the real one does; sent `[N]`,
# N bytes of a picture. How it was spoken to goes to `log`: `paced` when it is
# first let go so far and no further, `unpaced` when it is to print and never
# was.
#
# It goes wrong when it is told to, by files in the folder: with `refuses`
# there it says that the session cannot be started, and with `lost` it ends
# as an ssh does whose connection broke, both noted in `log`; `starting` has
# it say nothing for so many seconds once it has begun.
use strict; use warnings; use IO::Select;
binmode STDIN; binmode STDOUT;
exit 2 if ($ARGV[0] // '') ne 'attach';
my ($upto, $sent, $owed, $held) = (undef, 0, 0, '');
sub note { open my $log, '>>', "$ENV{HOME}/log" or die; syswrite $log, "$_[0] $$\n" }
sub frame { my ($kind, $body) = @_; my $all = $kind . pack('N', length $body) . $body; while (length $all) { my $n = syswrite STDOUT, $all or exit 0; substr $all, 0, $n, '' } }
sub output { frame('O', $_[0]); $sent += length $_[0] }
if (-e "$ENV{HOME}/lost") { note('lost'); exit 255 }
syswrite STDOUT, "\x1eHEXCODE-AGENT-1\x1e\n";
if (open my $f, '<', "$ENV{HOME}/starting") { select undef, undef, undef, <$f> }
if (-e "$ENV{HOME}/refuses") { note('refuses'); frame('!', 'could not start the session: No space left on device (os error 28)'); exit 4 }
my $in = IO::Select->new(\*STDIN);
while (1) {
    my $may = !defined $upto ? $owed : $upto - $sent;
    if ($owed > 0 && $may > 0) { my $n = (sort { $a <=> $b } $owed, $may, 8192)[0]; output('x' x $n); $owed -= $n }
    next if !$in->can_read($owed > 0 && $may > 0 ? 0 : 60);
    sysread(STDIN, $held, 65536, length $held) or exit 0;
    while (length $held >= 5) {
        my ($kind, $length) = unpack 'aN', $held;
        last if length $held < 5 + $length;
        my $body = substr $held, 5, $length; substr $held, 0, 5 + $length, '';
        if ($kind eq 'H') {
            my ($offset) = $body =~ /"offset":(\d+)/;
            frame('W', qq({"offset":$offset,"gap":false,"live_from":$offset,"fresh":true,"sees_out":true}));
        }
        elsif ($kind eq 'I' && $body =~ /^\{(\d+)\}$/) { note('unpaced') if !defined $upto; $owed += $1 }
        elsif ($kind eq 'I' && $body =~ /^\[(\d+)\]$/) { my $left = $1; while ($left > 0) { my $n = $left < 32768 ? $left : 32768; frame('P', pack('Q>', 1) . 'd' . 'y' x $n); $left -= $n } output('[sent]') }
        elsif ($kind eq 'I') { output($body) }
        elsif ($kind eq 'G') {
            if ($body =~ /"upto":(\d+)/) { note('paced') if !defined $upto; $upto = $1 }
            frame('G', qq({"pong":$1})) if $body =~ /"ping":(\d+)/;
        }
        elsif ($kind eq 'K') { frame('X', '{"code":0,"seen_out":true}'); exit 0 }
    }
}
