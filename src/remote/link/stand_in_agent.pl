#!/usr/bin/perl
# A stand-in for the agent's `attach` in the tests of `link`: a session
# that is always there, and says back what is typed.
use strict; use warnings;
binmode STDIN; binmode STDOUT;
exit 2 if ($ARGV[0] // '') ne 'attach';
sub frame { my ($kind, $body) = @_; syswrite STDOUT, $kind . pack('N', length $body) . $body }
sub take { my ($n, $all) = ($_[0], ''); while (length $all < $n) { sysread(STDIN, $all, $n - length $all, length $all) or exit 0 } $all }
syswrite STDOUT, "\x1eHEXCODE-AGENT-1\x1e\n";
while (1) {
    my ($kind, $length) = unpack 'aN', take(5);
    my $body = $length ? take($length) : '';
    if ($kind eq 'H') {
        my ($offset) = $body =~ /"offset":(\d+)/;
        frame('W', qq({"offset":$offset,"gap":false,"live_from":$offset,"fresh":true,"sees_out":true}));
    }
    elsif ($kind eq 'I') { frame('O', $body) }
    elsif ($kind eq 'G' && $body =~ /"ping":(\d+)/) { frame('G', qq({"pong":$1})) }
    elsif ($kind eq 'K') { frame('X', '{"code":0,"seen_out":true}'); exit 0 }
}
